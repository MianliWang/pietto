//! Mirror of `pietto._project.project_sql_plan_source_maps` (`src/pietto/_project/project_sql_plan_source_maps.py`, 1799 lines; Pietto 191f0eed).
//!
//! Python's `id()` keys become [`NodeId`]s for AST nodes (one arena per call) and shared-object
//! addresses ([`PyId`]) for retained records. Every function that Python lets raise returns
//! `Result<_, Raised>`; the public builders map the classes Python catches as Python does.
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
)]
// Python names kept (RS-6)
// Plan refs and records hash by identity (`eq=False`), so their interior caches never move a key.
#![allow(clippy::mutable_key_type)]

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, FieldValue, NodeId, NodeKind};
use pietto_diag::errors::Diagnostic;
use pietto_project_core::_project::model::{ProjectDeclarationOccurrenceIdentity, ProjectRowField};
use pietto_project_core::_project::module_attribution::{
    _ProjectModuleAttributionAuthority, ProjectModuleAccessHop, ProjectModuleFacadeAttribution,
    ProjectModuleFacadeOccurrenceIdentity, ProjectModuleImportAttribution,
    ProjectModuleImportOccurrenceIdentity, ProjectModuleOriginPath,
    ProjectModuleReferenceAttribution, ProjectModuleReferenceOccurrenceIdentity,
    ProjectModuleReferenceProvenance,
};
use pietto_project_core::_project::module_carrier::ProjectLogicalModule;
use pietto_project_core::_project::module_catalog::{
    ProjectDeclarationOccurrence, occ_def_raw, table_function_input,
};
use pietto_project_core::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression;
use pietto_qbir::_project::project_query_block_ir_inspection::_predicate_expressions;
use pietto_qbir::py::PyId;
use pietto_semantic::py::TableDefOrQueryDef;
use pietto_semantic::semantic::existence_generators::{AnyUseInfo, AnyValueInfo};
use pietto_semantic::semantic::model::{RelationshipArgumentInfo, RelationshipCallInfo};
use pietto_semantic::semantic::window_semantics::NamedWindowBaseResolution;

use crate::_project::project_sql_plan::{
    ProjectSQLInputUse, ProjectSQLOrigin, ProjectSQLOriginEvidence, ProjectSQLOriginProvenance,
    ProjectSQLOriginRole, ProjectSQLPlan, ProjectSQLPlanRef, ProjectSQLPlanRefKind,
    ProjectSQLSourceBinding, Raised,
};
use crate::_project::project_sql_plan_aggregation as aggregation;
use crate::_project::project_sql_plan_expressions as row;
use crate::_project::project_sql_plan_literals::{
    ProjectSQLFixedEnvelope, ProjectSQLLiteralPolicy, Witness as LiteralWitness,
};
use crate::_project::project_sql_plan_requirements::issues_once;
use crate::_project::project_sql_plan_verification::{
    ProjectSQLPlanVerification, cause_raw, evidence_id, verify_project_sql_plan,
};
use crate::_project::project_sql_plan_windows::{ProjectSQLWindow, Witness as WindowWitness};
use crate::py::{
    ProjectSQLMappedSubjectOrProjectSQLSourceMapEntry as Endpoint,
    ProjectSQLPlanOrProjectSQLPlanUnavailable, ProjectSQLPlanScopeOrProjectSQLPlanRef as Subject,
    ProjectSQLSourceMapEntryOrProjectSQLMappedSubject as Target, SpanOrSourceLocation,
};

/// py: `_project/project_sql_plan_source_maps.py:45` (the abstract `ast.Node` and
/// `ast.Expression` have no instances; `ConstantDef` is not in Python's set).
pub const _KNOWN_NODES: &[NodeKind] = &[
    NodeKind::LiteralExpr,
    NodeKind::NameExpr,
    NodeKind::DottedNameExpr,
    NodeKind::CallExpr,
    NodeKind::UnaryExpr,
    NodeKind::ConditionalExpr,
    NodeKind::MembershipExpr,
    NodeKind::RelationExistsExpr,
    NodeKind::RelationScalarExpr,
    NodeKind::RelationMembershipExpr,
    NodeKind::CollectRelationExpr,
    NodeKind::CapturedFieldExpr,
    NodeKind::CastExpr,
    NodeKind::BinaryExpr,
    NodeKind::ComparisonExpr,
    NodeKind::BetweenExpr,
    NodeKind::IsNullExpr,
    NodeKind::ParameterRefExpr,
    NodeKind::AuthoredWindowNullTreatment,
    NodeKind::AuthoredWindowNthDirection,
    NodeKind::NamedWindowReference,
    NodeKind::TypeArgument,
    NodeKind::TypeExpr,
    NodeKind::Parameter,
    NodeKind::EnsureClause,
    NodeKind::Annotation,
    NodeKind::TypeDef,
    NodeKind::EnumDef,
    NodeKind::FieldDef,
    NodeKind::CheckDef,
    NodeKind::UniqueDef,
    NodeKind::IndexDef,
    NodeKind::ShapeDef,
    NodeKind::ConstraintDef,
    NodeKind::DeriveDef,
    NodeKind::SourceDef,
    NodeKind::RelationshipEndpoint,
    NodeKind::RelationshipMatchClause,
    NodeKind::RelationshipMetadata,
    NodeKind::RelationshipTemplate,
    NodeKind::RelationshipParameter,
    NodeKind::QueryLetDeclaration,
    NodeKind::FunctionDef,
    NodeKind::AnyExpr,
    NodeKind::GeneratorExpr,
    NodeKind::JoinFilterClause,
    NodeKind::ImportItem,
    NodeKind::ImportStatement,
    NodeKind::ExportItem,
    NodeKind::ExportStatement,
    NodeKind::FromClause,
    NodeKind::JoinOnClause,
    NodeKind::JoinTraversalStep,
    NodeKind::JoinClause,
    NodeKind::LetBinding,
    NodeKind::LetClause,
    NodeKind::WhereClause,
    NodeKind::GroupByItem,
    NodeKind::GroupByClause,
    NodeKind::GroupingSets,
    NodeKind::GroupingSet,
    NodeKind::SelectItem,
    NodeKind::SatisfyingClause,
    NodeKind::QualifyClause,
    NodeKind::OrderItem,
    NodeKind::WindowSpec,
    NodeKind::NamedWindowDeclaration,
    NodeKind::WindowExpr,
    NodeKind::OrderByClause,
    NodeKind::LimitClause,
    NodeKind::DistinctClause,
    NodeKind::TableDef,
    NodeKind::QueryParameter,
    NodeKind::QueryDef,
    NodeKind::SetOperand,
    NodeKind::SetOperationBody,
    NodeKind::SetRelationDef,
    NodeKind::BlockRelationDef,
    NodeKind::LetRelationDef,
    NodeKind::ValuesBody,
    NodeKind::ValuesColumn,
    NodeKind::ValuesRow,
    NodeKind::ValuesRelationDef,
    NodeKind::CaptureClause,
    NodeKind::TableFunctionFromClause,
    NodeKind::TableFunctionRelationDef,
    NodeKind::UnnestRelationDef,
    NodeKind::SelectBody,
    NodeKind::Script,
];

/// py: `_project/project_sql_plan_source_maps.py:141`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLSourceNature {
    /// `SYNTAX_CORRESPONDENCE`
    SyntaxCorrespondence,
    /// `GENERATED`
    Generated,
}
impl ProjectSQLSourceNature {
    pub const ALL: &'static [Self] = &[Self::SyntaxCorrespondence, Self::Generated];
    pub fn value(self) -> &'static str {
        match self {
            Self::SyntaxCorrespondence => "syntax_correspondence",
            Self::Generated => "generated_structure",
        }
    }
}
impl PartialOrd for ProjectSQLSourceNature {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLSourceNature {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_source_maps.py:214`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLSourceAssociationKind {
    /// `CAUSE`
    Cause,
    /// `EXPRESSION_BODY`
    ExpressionBody,
    /// `FIELD_DECLARATION`
    FieldDeclaration,
    /// `TYPE_REFERENCE`
    TypeReference,
    /// `REFERENCED_DECLARATION`
    ReferencedDeclaration,
    /// `IMPORT`
    Import,
    /// `EXPORT`
    Export,
    /// `CONNECTOR`
    Connector,
    /// `EFFECTIVE_WINDOW`
    EffectiveWindow,
    /// `WINDOW_COMPONENT`
    WindowComponent,
    /// `NAMED_WINDOW`
    NamedWindow,
    /// `PREDICATE_CALL`
    PredicateCall,
    /// `PREDICATE_BODY`
    PredicateBody,
    /// `PREDICATE_ARGUMENT`
    PredicateArgument,
    /// `NORMALIZED_EXPRESSION`
    NormalizedExpression,
    /// `ANY_EXPANSION`
    AnyExpansion,
    /// `ANY_VALUE_EXPANSION`
    AnyValueExpansion,
    /// `GENERATED_PREDICATE_CALL`
    GeneratedPredicateCall,
    /// `GENERATED_PREDICATE_ARGUMENT`
    GeneratedPredicateArgument,
}
impl ProjectSQLSourceAssociationKind {
    pub const ALL: &'static [Self] = &[
        Self::Cause,
        Self::ExpressionBody,
        Self::FieldDeclaration,
        Self::TypeReference,
        Self::ReferencedDeclaration,
        Self::Import,
        Self::Export,
        Self::Connector,
        Self::EffectiveWindow,
        Self::WindowComponent,
        Self::NamedWindow,
        Self::PredicateCall,
        Self::PredicateBody,
        Self::PredicateArgument,
        Self::NormalizedExpression,
        Self::AnyExpansion,
        Self::AnyValueExpansion,
        Self::GeneratedPredicateCall,
        Self::GeneratedPredicateArgument,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Cause => "authored_cause",
            Self::ExpressionBody => "expression_body",
            Self::FieldDeclaration => "field_declaration",
            Self::TypeReference => "type_reference",
            Self::ReferencedDeclaration => "referenced_declaration",
            Self::Import => "import_item",
            Self::Export => "export_item",
            Self::Connector => "source_connector",
            Self::EffectiveWindow => "effective_to_authored_window",
            Self::WindowComponent => "authored_or_inherited_window_component",
            Self::NamedWindow => "named_window_declaration",
            Self::PredicateCall => "relationship_predicate_call",
            Self::PredicateBody => "relationship_predicate_body",
            Self::PredicateArgument => "relationship_predicate_argument",
            Self::NormalizedExpression => "normalized_expression",
            Self::AnyExpansion => "existence_generator_expansion",
            Self::AnyValueExpansion => "existence_value_expansion",
            Self::GeneratedPredicateCall => "relationship_predicate_generated_call",
            Self::GeneratedPredicateArgument => "relationship_predicate_generated_argument",
        }
    }
}
impl PartialOrd for ProjectSQLSourceAssociationKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLSourceAssociationKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_source_maps.py:236`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLPositionAvailability {
    /// `COMPLETE`
    Complete,
    /// `PARTIAL`
    Partial,
    /// `UNAVAILABLE`
    Unavailable,
}
impl ProjectSQLPositionAvailability {
    pub const ALL: &'static [Self] = &[Self::Complete, Self::Partial, Self::Unavailable];
    pub fn value(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Partial => "partial",
            Self::Unavailable => "unavailable",
        }
    }
}
impl PartialOrd for ProjectSQLPositionAvailability {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLPositionAvailability {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_source_maps.py:318`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLSourceEndpointKind {
    /// `ORIGIN`
    Origin,
    /// `SUBJECT`
    Subject,
}
impl ProjectSQLSourceEndpointKind {
    pub const ALL: &'static [Self] = &[Self::Origin, Self::Subject];
    pub fn value(self) -> &'static str {
        match self {
            Self::Origin => "origin_ref",
            Self::Subject => "subject_ref",
        }
    }
}
impl PartialOrd for ProjectSQLSourceEndpointKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLSourceEndpointKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_source_maps.py:146`
pub use crate::_project::project_sql_plan::ProjectSQLOriginRole as R;

/// py: `_project/project_sql_plan_source_maps.py:147`
pub const SYNTAX_ROLES: &[ProjectSQLOriginRole] = &[
    R::Expression,
    R::LetValue,
    R::Filter,
    R::Projection,
    R::GroupKey,
    R::Aggregate,
    R::AggregateProjection,
    R::Window,
    R::WindowUse,
    R::WindowArgument,
    R::WindowProjection,
    R::RelationshipMatch,
    R::Distinct,
    R::Order,
    R::OrderItem,
    R::OrderExpression,
    R::ResultLimit,
    R::Collect,
    R::Unnest,
];

/// py: `_project/project_sql_plan_source_maps.py:168`
pub const GENERATED_ROLES: &[ProjectSQLOriginRole] = &[
    R::SelectedOwner,
    R::Definition,
    R::SourceDescriptor,
    R::SourcePort,
    R::InputUse,
    R::InputPort,
    R::ExpressionBlockUse,
    R::Capture,
    R::StageExport,
    R::Export,
    R::Boundary,
    R::Symbol,
    R::Demand,
    R::SelectBlock,
    R::StagePort,
    R::ExpressionSite,
    R::Operand,
    R::Join,
    R::JoinInput,
    R::JoinPort,
    R::JoinTail,
    R::SingleMatch,
    R::SingleMatchProof,
    R::Aggregation,
    R::AggregateRisk,
    R::WindowPolicy,
    R::ResultBoundary,
    R::ResultPort,
    R::QuotientField,
    R::OrderUse,
    R::HiddenOrderRequirement,
    R::ResultExport,
    R::SetBody,
    R::SetOperand,
    R::SetInput,
    R::SetColumn,
    R::ValuesBody,
    R::ValuesColumn,
    R::LiteralSite,
    R::LiteralSlot,
    R::FixedLiteralValue,
    R::BindUse,
];

/// Python identity (`eq=False`): equal only to itself.
macro_rules! identity {
    ($($ty:ident),+ $(,)?) => {$(
        impl PartialEq for $ty {
            fn eq(&self, other: &Self) -> bool {
                std::ptr::eq(self, other)
            }
        }
        impl Eq for $ty {}
        impl Hash for $ty {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                std::ptr::hash(self, state)
            }
        }
    )+};
}

identity!(
    ProjectSQLSourcePosition,
    ProjectSQLMappedSource,
    ProjectSQLSourceSite,
    ProjectSQLSourceMapEntry,
    ProjectSQLSourceAssociation,
    ProjectSQLLegacySourcePosition,
    ProjectSQLMappedSubject,
    ProjectSQLSourceLink,
    _Member,
    ProjectSQLSourceMapIndexes,
    ProjectSQLSourceMap,
    ProjectSQLSourceMapVerification,
    ProjectSQLSourceExplanation,
    ProjectSQLSourceMapInspection,
);

/// py: `_project/project_sql_plan_source_maps.py:243`
#[derive(Debug)]
pub struct ProjectSQLSourcePosition {
    pub original: Option<SpanOrSourceLocation>,
    /// The node whose own `span` object `original` is (Python's identity of `original`).
    pub original_node: Option<NodeId>,
    pub path: Option<pyvalue::PyStr>,
    pub line: Option<i64>,
    pub column: Option<i64>,
    pub end_line: Option<i64>,
    pub end_column: Option<i64>,
    pub availability: ProjectSQLPositionAvailability,
}

/// py: `_project/project_sql_plan_source_maps.py:254`
#[derive(Debug)]
pub struct ProjectSQLMappedSource {
    pub position: i64,
    pub module: Arc<ProjectLogicalModule>,
    pub parsed: Arc<pietto_project_core::_project::model::ProjectParsedInput>,
}
impl ProjectSQLMappedSource {
    /// py: line 260
    pub fn display_path(&self) -> pyvalue::PyStr {
        self.module.path.clone()
    }
}

/// py: `_project/project_sql_plan_source_maps.py:265`
#[derive(Debug)]
pub struct ProjectSQLSourceSite {
    pub position: i64,
    pub source: Arc<ProjectSQLMappedSource>,
    pub occurrence: NodeId,
    pub container: NodeId,
    pub declaration: Option<Arc<ProjectDeclarationOccurrence>>,
    pub location: Arc<ProjectSQLSourcePosition>,
}

/// py: `_project/project_sql_plan_source_maps.py:275`
pub struct ProjectSQLSourceMapEntry {
    pub position: i64,
    pub original: Arc<ProjectSQLOrigin>,
    pub nature: ProjectSQLSourceNature,
    /// A closed original role plus its original evidence/antecedents is the reason.
    pub generated_reason: Option<ProjectSQLOriginRole>,
    pub consuming_definition: Arc<ProjectSQLPlanRef>,
}
impl ProjectSQLSourceMapEntry {
    /// py: line 284
    pub fn r#ref(&self) -> Arc<ProjectSQLPlanRef> {
        self.original.r#ref.clone()
    }
    /// py: line 288
    pub fn subject(&self) -> Subject {
        self.original.subject.clone()
    }
}

/// The `evidence` an association carries (Python `object`): the record its route read.
#[derive(Clone)]
pub enum SourceEvidence {
    /// `origin.evidence`.
    Origin(ProjectSQLOriginEvidence),
    /// `origin.cause` (an expression body's clause).
    Cause(crate::_project::project_sql_plan::ProjectSQLCause),
    PredicateCall(Arc<RelationshipCallInfo>),
    PredicateArgument(Arc<RelationshipArgumentInfo>),
    PredicateExpression(Arc<ProjectRelationshipPredicateExpression>),
    AnyUse(Arc<AnyUseInfo>),
    AnyValue(Arc<AnyValueInfo>),
    Reference(aggregation::Reference),
    Import(Arc<ProjectModuleImportAttribution>),
    Facade(Arc<ProjectModuleFacadeAttribution>),
    Declaration(Arc<ProjectDeclarationOccurrence>),
    ReferenceAttribution(Arc<ProjectModuleReferenceAttribution>),
    RowField(Arc<ProjectRowField>),
    Source(Arc<ProjectSQLSourceBinding>),
    Window(Arc<ProjectSQLWindow>),
    NamedWindowBase(Arc<NamedWindowBaseResolution>),
}

/// `id(value)`: an AST node is its arena index; any other record its address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectId {
    Node(NodeId),
    Shared(usize),
}

impl SourceEvidence {
    /// `id(evidence)`.
    pub fn id(&self) -> ObjectId {
        use aggregation::Reference as F;
        let shared = ObjectId::Shared;
        match self {
            Self::Origin(e) => shared(evidence_id(e)),
            Self::Cause(c) => ObjectId::Node(cause_raw(c)),
            Self::PredicateCall(x) => shared(x.py_id()),
            Self::PredicateArgument(x) => shared(x.py_id()),
            Self::PredicateExpression(x) => shared(x.py_id()),
            Self::AnyUse(x) => shared(x.py_id()),
            Self::AnyValue(x) => shared(x.py_id()),
            Self::Reference(r) => match r {
                F::Expression(e) => ObjectId::Node(e.raw()),
                F::ProjectModuleExpressionReferenceFact(x) => shared(x.py_id()),
                F::ProjectJoinedNamespaceReferenceResolution(x) => {
                    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as J;
                    match x {
                        J::ProjectJoinedLetReferenceResolution(x) => shared(x.py_id()),
                        J::ProjectScalarReferenceResolution(x) => shared(x.py_id()),
                    }
                }
                F::ProjectRelationClauseDependencyFact(x) => shared(x.py_id()),
                F::ProjectJoinedSatisfyingOutputReference(x) => shared(x.py_id()),
                F::ProjectJoinedSatisfyingAggregateReference(x) => shared(x.py_id()),
            },
            Self::Import(x) => shared(x.py_id()),
            Self::Facade(x) => shared(x.py_id()),
            Self::Declaration(x) => shared(x.py_id()),
            Self::ReferenceAttribution(x) => shared(x.py_id()),
            Self::RowField(x) => shared(x.py_id()),
            Self::Source(x) => shared(x.py_id()),
            Self::Window(x) => shared(x.py_id()),
            Self::NamedWindowBase(x) => shared(x.py_id()),
        }
    }
}

/// py: `_project/project_sql_plan_source_maps.py:293`
pub struct ProjectSQLSourceAssociation {
    pub position: i64,
    pub entry: Arc<ProjectSQLSourceMapEntry>,
    pub site: Arc<ProjectSQLSourceSite>,
    pub kind: ProjectSQLSourceAssociationKind,
    pub observed: NodeId,
    pub evidence: SourceEvidence,
    pub path: Option<Arc<ProjectModuleOriginPath>>,
    pub hop: Option<Arc<ProjectModuleAccessHop>>,
}

/// py: `_project/project_sql_plan_source_maps.py:305`
pub struct ProjectSQLLegacySourcePosition {
    pub position: i64,
    pub entry: Arc<ProjectSQLSourceMapEntry>,
    pub field: Arc<ProjectRowField>,
    pub location: Arc<ProjectSQLSourcePosition>,
}

/// py: `_project/project_sql_plan_source_maps.py:313`
pub struct ProjectSQLMappedSubject {
    pub r#ref: Subject,
    pub origins: Vec<Arc<ProjectSQLSourceMapEntry>>,
}

/// py: `_project/project_sql_plan_source_maps.py:324`
pub struct ProjectSQLSourceLink {
    pub position: i64,
    pub ordinal: i64,
    pub origin: Arc<ProjectSQLSourceMapEntry>,
    pub kind: ProjectSQLSourceEndpointKind,
    pub target: Target,
}

/// `link.target.ref`.
fn target_ref(target: &Target) -> Subject {
    match target {
        Target::ProjectSQLSourceMapEntry(entry) => Subject::ProjectSQLPlanRef(entry.r#ref()),
        Target::ProjectSQLMappedSubject(subject) => subject.r#ref.clone(),
    }
}

/// py: `_project/project_sql_plan_source_maps.py:333`
#[derive(Debug)]
pub struct _Member {
    pub module: Arc<ProjectLogicalModule>,
    pub node: NodeId,
    pub container: NodeId,
    pub declaration: Option<Arc<ProjectDeclarationOccurrence>>,
}

/// `membership`'s map: `(module position, id(node))` to the node's members, in first-seen order.
pub type Members = IndexMap<(i64, NodeId), Vec<Arc<_Member>>>;

/// `membership`'s result, one per public call (owner 2026-12-12, X1 A; PL.161), with the two
/// lookups every source map reads from its members.
pub struct Membership {
    pub modules: Vec<Arc<ProjectLogicalModule>>,
    pub members: Arc<Members>,
    /// `_SourceTables.members_by_node`.
    pub by_node: Arc<IndexMap<NodeId, Vec<Arc<_Member>>>>,
    /// The members' nodes, which `_normalization_source_routes` keeps.
    pub authored: HashSet<NodeId>,
}

/// One association route: Python's `(kind, node, observed, evidence, path, hop)` tuple.
#[derive(Clone)]
pub struct Route {
    pub kind: ProjectSQLSourceAssociationKind,
    pub node: NodeId,
    pub observed: NodeId,
    pub evidence: SourceEvidence,
    pub path: Option<Arc<ProjectModuleOriginPath>>,
    pub hop: Option<Arc<ProjectModuleAccessHop>>,
}

impl Route {
    fn new(
        kind: ProjectSQLSourceAssociationKind,
        node: NodeId,
        observed: NodeId,
        evidence: SourceEvidence,
    ) -> Self {
        Self {
            kind,
            node,
            observed,
            evidence,
            path: None,
            hop: None,
        }
    }

    /// `tuple(id(value) for value in route)`.
    fn key(
        &self,
    ) -> (
        ProjectSQLSourceAssociationKind,
        NodeId,
        NodeId,
        ObjectId,
        usize,
        usize,
    ) {
        (
            self.kind,
            self.node,
            self.observed,
            self.evidence.id(),
            self.path.as_ref().map_or(0, PyId::py_id),
            self.hop.as_ref().map_or(0, PyId::py_id),
        )
    }
}

/// py: `_project/project_sql_plan_source_maps.py:340`
pub struct _SourceTables {
    pub composition_routes: IndexMap<Arc<ProjectSQLPlanRef>, Vec<Route>>,
    pub predicate_routes: IndexMap<NodeId, Vec<Route>>,
    pub members_by_node: Arc<IndexMap<NodeId, Vec<Arc<_Member>>>>,
    pub uses: IndexMap<Arc<ProjectSQLPlanRef>, Arc<ProjectSQLInputUse>>,
    pub sources: IndexMap<Arc<ProjectSQLPlanRef>, Arc<ProjectSQLSourceBinding>>,
    pub windows: IndexMap<Arc<ProjectSQLPlanRef>, Arc<ProjectSQLWindow>>,
    pub declarations:
        Arc<IndexMap<Arc<ProjectDeclarationOccurrenceIdentity>, Arc<ProjectDeclarationOccurrence>>>,
    pub imports: Arc<
        IndexMap<
            Arc<ProjectModuleImportOccurrenceIdentity>,
            Vec<Arc<ProjectModuleImportAttribution>>,
        >,
    >,
    pub exports: Arc<
        IndexMap<
            Arc<ProjectModuleFacadeOccurrenceIdentity>,
            Vec<Arc<ProjectModuleFacadeAttribution>>,
        >,
    >,
    pub references: Arc<
        IndexMap<
            Arc<ProjectModuleReferenceOccurrenceIdentity>,
            Arc<ProjectModuleReferenceAttribution>,
        >,
    >,
    pub references_by_node: Arc<IndexMap<NodeId, Vec<Arc<ProjectModuleReferenceAttribution>>>>,
    pub provenance: Arc<
        IndexMap<
            Arc<ProjectModuleReferenceOccurrenceIdentity>,
            Vec<Arc<ProjectModuleReferenceProvenance>>,
        >,
    >,
}

/// py: `_project/project_sql_plan_source_maps.py:385`
pub struct ProjectSQLSourceMapIndexes {
    pub origins: IndexMap<Arc<ProjectSQLPlanRef>, Arc<ProjectSQLSourceMapEntry>>,
    pub subjects: IndexMap<Subject, Arc<ProjectSQLMappedSubject>>,
    pub associations: IndexMap<Arc<ProjectSQLPlanRef>, Vec<Arc<ProjectSQLSourceAssociation>>>,
    pub by_site: IndexMap<Arc<ProjectSQLSourceSite>, Vec<Arc<ProjectSQLSourceAssociation>>>,
    pub by_source: IndexMap<Arc<ProjectSQLMappedSource>, Vec<Arc<ProjectSQLSourceAssociation>>>,
    pub occurrences: Arc<Members>,
    pub reverse: IndexMap<(i64, NodeId), Vec<Arc<ProjectSQLSourceAssociation>>>,
    pub antecedents: IndexMap<Arc<ProjectSQLPlanRef>, Vec<Arc<ProjectSQLSourceLink>>>,
    pub dependents: IndexMap<Subject, Vec<Arc<ProjectSQLSourceLink>>>,
}

/// py: `_project/project_sql_plan_source_maps.py:406`. Closed: only
/// [`build_project_sql_source_map`] makes one (Python's `__init__` raises `TypeError`).
pub struct ProjectSQLSourceMap {
    pub source_verification: Arc<ProjectSQLPlanVerification>,
    pub plan: Arc<ProjectSQLPlan>,
    pub literal_policy: ProjectSQLLiteralPolicy,
    pub envelope: Arc<ProjectSQLFixedEnvelope>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub sources: Vec<Arc<ProjectSQLMappedSource>>,
    pub sites: Vec<Arc<ProjectSQLSourceSite>>,
    pub entries: Vec<Arc<ProjectSQLSourceMapEntry>>,
    pub subjects: Vec<Arc<ProjectSQLMappedSubject>>,
    pub associations: Vec<Arc<ProjectSQLSourceAssociation>>,
    pub legacy_positions: Vec<Arc<ProjectSQLLegacySourcePosition>>,
    pub links: Vec<Arc<ProjectSQLSourceLink>>,
    pub indexes: Arc<ProjectSQLSourceMapIndexes>,
    /// Set once its complete check passed against its own `source_verification`.
    pub proven: pietto_project_base::_project::project_verification_scope::Proven,
}

/// The exception classes every `except` in this module names.
fn caught(raised: &Raised) -> bool {
    matches!(
        raised.class,
        "AttributeError" | "IndexError" | "KeyError" | "TypeError" | "ValueError"
    )
}

fn key_error(what: &str) -> Raised {
    Raised::new("KeyError", what)
}

/// `getattr(node, name)` for a field holding a node.
fn node_field(ast: &Ast, raw: NodeId, name: &str) -> Result<NodeId, Raised> {
    ast.fields(raw)
        .into_iter()
        .find_map(|(field, value)| match value {
            FieldValue::Node(id) if field == name => Some(id),
            _ => None,
        })
        .ok_or_else(|| Raised::new("AttributeError", name))
}

/// `isinstance(value, ast.Node)` (the two frame classes are not `Node`s).
fn ast_node(ast: &Ast, value: &FieldValue) -> Option<NodeId> {
    match value {
        FieldValue::Node(id) if ast.node(*id).span().is_some() => Some(*id),
        _ => None,
    }
}

/// `a is b` for walked values: only nodes keep an identity in Rust; a shared tuple or leaf
/// walks to the same result as two equal ones.
fn same_object(a: &FieldValue, b: &FieldValue) -> bool {
    matches!((a, b), (FieldValue::Node(x), FieldValue::Node(y)) if x == y)
}

/// `type(a) is type(b)` for an arena node `b`.
fn same_kind(ast: &Ast, a: &FieldValue, b: NodeId) -> bool {
    matches!(a, FieldValue::Node(x) if ast.kind(*x) == ast.kind(b))
}

fn owner_raw(owner: &TableDefOrQueryDef) -> NodeId {
    match owner {
        TableDefOrQueryDef::TableDef(id) => id.raw(),
        TableDefOrQueryDef::QueryDef(id) => id.raw(),
    }
}

/// `id(expression.site)`.
fn site_id(site: &row::ProjectSQLSite) -> usize {
    use row::ProjectSQLSite as S;
    match site {
        S::ProjectSQLExpressionSite(v) => v.py_id(),
        S::ProjectSQLJoinedSite(v) => v.py_id(),
        S::ProjectSQLMatchSite(v) => v.py_id(),
        S::ProjectSQLAggregateSite(v) => v.py_id(),
        S::ProjectSQLQualifySite(v) => v.py_id(),
    }
}

/// A field holding one node, as that node.
trait AsNode {
    fn node(&self) -> NodeId;
}
impl AsNode for pietto_ast::ast_nodes::Expr {
    fn node(&self) -> NodeId {
        self.raw()
    }
}
impl<T> AsNode for pietto_ast::ast_nodes::Id<T> {
    fn node(&self) -> NodeId {
        self.raw()
    }
}
impl AsNode for crate::py::NameExprOrDottedNameExpr {
    fn node(&self) -> NodeId {
        match self {
            Self::NameExpr(id) => id.raw(),
            Self::DottedNameExpr(id) => id.raw(),
        }
    }
}

/// `id(expression.expression)`.
fn expression_raw(value: &row::ProjectSQLExpression) -> NodeId {
    macro_rules! raw {
        ($($variant:ident),+ $(,)?) => {
            match value { $(row::ProjectSQLExpression::$variant(v) => AsNode::node(&v.expression),)+ }
        };
    }
    raw!(
        ProjectSQLLiteral,
        ProjectSQLBoundLiteral,
        ProjectSQLParameterRead,
        ProjectSQLReference,
        ProjectSQLJoinedReference,
        ProjectSQLMatchReference,
        ProjectSQLUnary,
        ProjectSQLBinary,
        ProjectSQLComparison,
        ProjectSQLIsNull,
        ProjectSQLBetween,
        ProjectSQLConditional,
        ProjectSQLMembership,
        ProjectSQLAny,
        ProjectSQLAnyReference,
        ProjectSQLRelationExists,
        ProjectSQLRelationScalar,
        ProjectSQLRelationMembership,
        ProjectSQLCapturedField,
        ProjectSQLCast,
        ProjectSQLScalarCall,
        ProjectSQLListOperation,
        ProjectSQLElementReference,
        ProjectSQLResultReference,
        ProjectSQLWindowReference,
        ProjectSQLAggregateArgumentCall,
    )
}

/// py: `_project/project_sql_plan_source_maps.py:425`
pub fn _require_plan(
    ast: &Ast,
    verification: &ProjectSQLPlanVerification,
) -> Result<Arc<ProjectSQLPlan>, Raised> {
    let refused =
        || Raised::value_error("Source maps require an exact current VERIFIED plan request.");
    if !verification.verified() {
        return Err(refused());
    }
    let ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) = &verification.plan else {
        return Err(refused());
    };
    let current = match verify_project_sql_plan(
        ast,
        &verification.plan,
        &verification.completed,
        &verification.analysis_bundle,
        &verification.selected_owner,
        verification.literal_policy,
        verification.envelope.as_ref(),
    ) {
        Ok(current) => current,
        Err(raised) if caught(&raised) => return Err(refused()),
        Err(raised) => return Err(raised),
    };
    if current.verified()
        && verification
            .envelope
            .as_ref()
            .is_some_and(|e| Arc::ptr_eq(e, &plan.fixed_envelope))
        && verification.literal_policy == plan.literal_policy
    {
        Ok(plan.clone())
    } else {
        Err(refused())
    }
}

/// py: `_project/project_sql_plan_source_maps.py:448`: closed AST containers only; never
/// descend into semantic evidence objects.
pub fn _children(ast: &Ast, value: &FieldValue) -> Vec<FieldValue> {
    match value {
        FieldValue::Node(id) => ast
            .fields(*id)
            .into_iter()
            .filter(|(name, _)| *name != "span")
            .map(|(_, child)| child)
            .collect(),
        FieldValue::Tuple(items) => items.clone(),
        FieldValue::Leaf => Vec::new(),
    }
}

const CONTAINERS: &[NodeKind] = &[
    NodeKind::FieldDef,
    NodeKind::NamedWindowDeclaration,
    NodeKind::ImportStatement,
    NodeKind::ExportStatement,
    NodeKind::RelationshipMetadata,
    NodeKind::RelationshipTemplate,
    NodeKind::FunctionDef,
    NodeKind::AnyExpr,
];

/// `membership`'s check in the call's shared results.
pub const MEMBERSHIP: &str = "project_sql_plan_source_maps.membership";

/// py: `_project/project_sql_plan_source_maps.py:459`: read the retained parsed modules once.
/// No loading, parsing or name lookup. One public call reads them once for all its owners (owner
/// 2026-12-12, X1 A; PL.161): the result depends on the attribution authority alone, the call
/// has one arena (blueprint 3.6), and an arena only grows.
pub fn membership(ast: &Ast, plan: &ProjectSQLPlan) -> Result<Arc<Membership>, Raised> {
    use pietto_project_base::_project::project_verification_scope::{Subject, shared};
    #[cfg(test)]
    crate::_project::project_sql_plan_requirements::calls::hit("maps.membership");
    let root = plan.scope.analysis_bundle.root();
    let authority = &root.base_plan.attribution._authority;
    let subject: Subject = authority.clone();
    shared(MEMBERSHIP, &[subject], || {
        let (modules, members) = _membership(ast, authority)?;
        Ok(Membership {
            modules,
            by_node: Arc::new(_buckets(members.values().flatten().cloned(), |m| m.node)),
            authored: members.values().flatten().map(|m| m.node).collect(),
            members: Arc::new(members),
        })
    })
}

/// `membership`'s walk.
fn _membership(
    ast: &Ast,
    authority: &_ProjectModuleAttributionAuthority,
) -> Result<(Vec<Arc<ProjectLogicalModule>>, Members), Raised> {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit(MEMBERSHIP);
    // A block owner is met at its authored node; its definition view shares every clause
    // node and stands for that authored node.
    let mut owners: HashMap<(usize, NodeId), Arc<ProjectDeclarationOccurrence>> = HashMap::new();
    // An Unnest let is not in its normalized body: its occurrence view stands for it at
    // the let's own span.
    let mut unnests: HashMap<usize, Vec<Arc<ProjectDeclarationOccurrence>>> = HashMap::new();
    for catalog in &authority.catalogs.catalogs {
        for owner in catalog.relation_owners() {
            owners.insert((catalog.module.py_id(), owner.authored()), owner);
        }
        unnests.insert(catalog.module.py_id(), catalog.unnests.clone());
    }
    let mut members = Members::new();
    for module in &authority.modules {
        let Some(parsed) = &module.parsed_input else {
            return Err(Raised::value_error(
                "Mapped sources require their original parsed input.",
            ));
        };
        let module_id = module.py_id();
        let uses = &parsed.existence_generators;
        let scalar_uses = &parsed.existence_values;
        let mut synthetic: HashSet<NodeId> = uses.iter().map(|u| u.clause.raw()).collect();
        synthetic.extend(
            scalar_uses
                .iter()
                .filter(|u| u.expression != u.authored_expression)
                .map(|u| u.expression.raw()),
        );
        let roots: Vec<NodeId> = std::iter::once(parsed.script.raw())
            .chain(parsed.scalar_callables.iter().map(|f| f.raw()))
            .collect();
        let mut pending: Vec<(
            FieldValue,
            Option<Arc<ProjectDeclarationOccurrence>>,
            NodeId,
        )> = roots
            .iter()
            .rev()
            .map(|&value| (FieldValue::Node(value), None, value))
            .collect();
        let generated: Vec<(&TableDefOrQueryDef, &TableDefOrQueryDef)> = uses
            .iter()
            .map(|u| (&u.authored_owner, &u.owner))
            .chain(scalar_uses.iter().map(|u| (&u.authored_owner, &u.owner)))
            .collect();
        for (authored_owner, owner) in generated.into_iter().rev() {
            let declaration = owners
                .get(&(module_id, owner_raw(owner)))
                .ok_or_else(|| key_error("owner"))?;
            pending.push((
                FieldValue::Node(owner_raw(authored_owner)),
                Some(declaration.clone()),
                owner_raw(owner),
            ));
        }
        let mut seen: HashSet<(NodeId, NodeId, usize)> = HashSet::new();
        while let Some((value, mut owner, mut container)) = pending.pop() {
            if let FieldValue::Node(raw) = value {
                if synthetic.contains(&raw) {
                    continue;
                }
                let is_node = ast.node(raw).span().is_some();
                if is_node && !_KNOWN_NODES.contains(&ast.kind(raw)) {
                    return Err(Raised::value_error("Unknown source AST node"));
                }
                let declaration = owners.get(&(module_id, raw)).cloned();
                if let Some(found) = &declaration {
                    owner = Some(found.clone());
                    container = occ_def_raw(&found.definition);
                } else if CONTAINERS.contains(&ast.kind(raw)) {
                    container = raw;
                }
                if is_node {
                    let key = (raw, container, owner.as_ref().map_or(0, PyId::py_id));
                    if !seen.insert(key) {
                        continue;
                    }
                    let member = |node, container| {
                        Arc::new(_Member {
                            module: module.clone(),
                            node,
                            container,
                            declaration: owner.clone(),
                        })
                    };
                    members
                        .entry((module.position, raw))
                        .or_default()
                        .push(member(raw, container));
                    if let Some(found) = &declaration {
                        let view = occ_def_raw(&found.definition);
                        if found.authored() == raw && view != raw {
                            members
                                .entry((module.position, view))
                                .or_default()
                                .push(member(view, view));
                            if table_function_input(ast, raw).is_some() {
                                // The body reads its table-function input through the FROM
                                // view written at that input's own span.
                                let read = node_field(ast, view, "from_clause")?;
                                members
                                    .entry((module.position, read))
                                    .or_default()
                                    .push(member(read, view));
                            }
                        }
                    }
                }
            }
            let children = _children(ast, &value);
            pending.extend(
                children
                    .into_iter()
                    .rev()
                    .map(|child| (child, owner.clone(), container)),
            );
        }
        for owner in unnests.get(&module_id).into_iter().flatten() {
            let view = occ_def_raw(&owner.definition);
            members
                .entry((module.position, view))
                .or_default()
                .push(Arc::new(_Member {
                    module: module.clone(),
                    node: view,
                    container: view,
                    declaration: Some(owner.clone()),
                }));
        }
    }
    Ok((authority.modules.clone(), members))
}

/// `_coordinates`' result: `(path, line, column, end_line, end_column)`.
pub type Coordinates = (
    Option<pyvalue::PyStr>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
);

/// py: `_project/project_sql_plan_source_maps.py:567`
pub fn _coordinates(location: Option<&SpanOrSourceLocation>) -> Result<Coordinates, Raised> {
    let Some(location) = location else {
        return Ok((None, None, None, None, None));
    };
    let (path, line, column, end_line, end_column) = match location {
        SpanOrSourceLocation::Span(span) => (
            span.path.as_deref().cloned(),
            i64::from(span.line),
            i64::from(span.column),
            Some(i64::from(span.end_line)),
            Some(i64::from(span.end_column)),
        ),
        SpanOrSourceLocation::SourceLocation(value) => (
            value.path.clone(),
            value.line,
            value.column,
            value.end_line,
            value.end_column,
        ),
    };
    if line < 1 || column < 1 {
        return Err(Raised::value_error(
            "Source coordinates require positive exact integers.",
        ));
    }
    if end_line.is_some_and(|v| v < 1) || end_column.is_some_and(|v| v < 1) {
        return Err(Raised::value_error(
            "Source end coordinates require exact integers or original absence.",
        ));
    }
    let backwards = Raised::value_error("Source range ends before its start.");
    if end_line.is_some_and(|v| v < line) {
        return Err(backwards);
    }
    if let (Some(el), Some(ec)) = (end_line, end_column)
        && (el, ec) < (line, column)
    {
        return Err(backwards);
    }
    Ok((path, Some(line), Some(column), end_line, end_column))
}

/// py: `_project/project_sql_plan_source_maps.py:596`
pub fn allocate_position(
    location: Option<SpanOrSourceLocation>,
    original_node: Option<NodeId>,
) -> Result<Arc<ProjectSQLSourcePosition>, Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan_requirements::calls::hit("maps.allocate_position");
    let (path, line, column, end_line, end_column) = _coordinates(location.as_ref())?;
    use ProjectSQLPositionAvailability as A;
    let availability = if location.is_none() {
        A::Unavailable
    } else if [line, column, end_line, end_column].contains(&None) {
        A::Partial
    } else {
        A::Complete
    };
    Ok(Arc::new(ProjectSQLSourcePosition {
        original: location,
        original_node,
        path,
        line,
        column,
        end_line,
        end_column,
        availability,
    }))
}

/// py: `_project/project_sql_plan_source_maps.py:614`
pub fn _position_matches(
    actual: &ProjectSQLSourcePosition,
    original: Option<&SpanOrSourceLocation>,
) -> Result<bool, Raised> {
    use SpanOrSourceLocation as L;
    let same = match (&actual.original, original) {
        (None, None) => true,
        // shortcut: a Rust `Span` is a value, so `actual.original is original` compares it
        // by value; upgrade if spans become shared records.
        (Some(L::Span(a)), Some(L::Span(b))) => a == b,
        (Some(L::SourceLocation(a)), Some(L::SourceLocation(b))) => Arc::ptr_eq(a, b),
        _ => false,
    };
    if !same {
        return Ok(false);
    }
    let values = _coordinates(original)?;
    use ProjectSQLPositionAvailability as A;
    let expected = if original.is_none() {
        A::Unavailable
    } else if [values.1, values.2, values.3, values.4]
        .iter()
        .all(Option::is_some)
    {
        A::Complete
    } else {
        A::Partial
    };
    let given = (
        actual.path.clone(),
        actual.line,
        actual.column,
        actual.end_line,
        actual.end_column,
    );
    Ok(actual.availability == expected && given == values)
}

/// py: `_project/project_sql_plan_source_maps.py:638`
pub fn classify_origin(
    origin: &ProjectSQLOrigin,
) -> Result<(ProjectSQLSourceNature, Option<ProjectSQLOriginRole>), Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan_requirements::calls::hit("maps.classify_origin");
    if SYNTAX_ROLES.contains(&origin.role) {
        return Ok((ProjectSQLSourceNature::SyntaxCorrespondence, None));
    }
    if GENERATED_ROLES.contains(&origin.role) {
        return Ok((ProjectSQLSourceNature::Generated, Some(origin.role)));
    }
    Err(Raised::value_error("Unhandled source-map origin role."))
}

/// py: `_project/project_sql_plan_source_maps.py:646`
pub fn _buckets<K: Hash + Eq, V>(
    values: impl IntoIterator<Item = V>,
    key: impl Fn(&V) -> K,
) -> IndexMap<K, Vec<V>> {
    let mut result: IndexMap<K, Vec<V>> = IndexMap::new();
    for value in values {
        result.entry(key(&value)).or_default().push(value);
    }
    result
}

/// `id(value)` of a walked value that is a node, for the visited sets.
fn node_key(value: &FieldValue) -> Option<NodeId> {
    match value {
        FieldValue::Node(id) => Some(*id),
        _ => None,
    }
}

/// py: `_project/project_sql_plan_source_maps.py:653`: associate current plan owners' copied
/// nodes with their authored sources.
pub fn _predicate_source_routes(
    ast: &Ast,
    plan: &ProjectSQLPlan,
) -> Result<IndexMap<NodeId, Vec<Route>>, Raised> {
    use ProjectSQLSourceAssociationKind as K;
    let mut routes: IndexMap<NodeId, Vec<Route>> = IndexMap::new();
    let owners: HashSet<usize> = plan
        .bindings
        .definitions
        .iter()
        .map(|definition| definition.entry.owner().py_id())
        .collect();
    use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as J;
    let root = plan.scope.analysis_bundle.root();
    let origins = match &root.completed.roots.join_conditions {
        J::ProjectJoinConditionSet(set) => &set.predicates.origins,
        J::ProjectJoinConditionCompletion(completion) => &completion.historical.predicates.origins,
    };
    for value in _predicate_expressions(&root)? {
        if !owners.contains(&value.owner.py_id()) {
            continue;
        }
        let calls: HashMap<NodeId, &Arc<RelationshipCallInfo>> = value
            .calls
            .iter()
            .map(|call| (call.expanded.raw(), call))
            .collect();
        let mut pending = vec![(
            FieldValue::Node(value.authored.raw()),
            FieldValue::Node(value.expression.raw()),
        )];
        let mut visited: HashSet<(Option<NodeId>, NodeId)> = HashSet::new();
        while let Some((authored, normalized)) = pending.pop() {
            let normalized_node = ast_node(ast, &normalized);
            if let Some(n) = normalized_node
                && !visited.insert((node_key(&authored), n))
            {
                // `max(a, b)` holds each argument twice, in its test and in its value.
                continue;
            }
            let call = node_key(&normalized).and_then(|n| calls.get(&n));
            if let Some(call) = call {
                let body = ast.get(call.template.declaration).body.raw();
                let mut copied = vec![(FieldValue::Node(body), normalized.clone())];
                let mut copied_nodes: HashSet<(Option<NodeId>, NodeId)> = HashSet::new();
                while let Some((original, expanded)) = copied.pop() {
                    if same_object(&original, &expanded) {
                        continue;
                    }
                    if let Some(e) = ast_node(ast, &expanded) {
                        if !copied_nodes.insert((node_key(&original), e)) {
                            return Err(Raised::value_error(
                                "Predicate expansion requires distinct tree occurrences.",
                            ));
                        }
                        if !same_kind(ast, &original, e) {
                            return Err(Raised::value_error(
                                "Predicate expansion lost its template structure.",
                            ));
                        }
                        let o = node_key(&original).expect("same_kind holds for nodes only");
                        let local = routes.entry(e).or_default();
                        let evidence = SourceEvidence::PredicateCall((*call).clone());
                        local.push(Route::new(
                            K::PredicateCall,
                            call.call.raw(),
                            e,
                            evidence.clone(),
                        ));
                        // Trace through each composed body to the retained AST.
                        // The renamed role below still identifies the outer argument.
                        let sources = origins.authored(o).unwrap_or(std::slice::from_ref(&o));
                        for &source in sources {
                            local.push(Route::new(K::PredicateBody, source, e, evidence.clone()));
                        }
                        if let Some(dotted) = ast.cast::<pietto_ast::ast_nodes::DottedNameExpr>(o) {
                            let first = ast.get(dotted).parts.first().ok_or_else(|| {
                                Raised::new("IndexError", "tuple index out of range")
                            })?;
                            for argument in &call.arguments {
                                if *first == ast.get(argument.parameter).name {
                                    local.push(Route::new(
                                        K::PredicateArgument,
                                        argument.argument.raw(),
                                        e,
                                        SourceEvidence::PredicateArgument(argument.clone()),
                                    ));
                                }
                            }
                        }
                    }
                    let (before, after) = (_children(ast, &original), _children(ast, &expanded));
                    if before.len() != after.len() {
                        return Err(Raised::value_error(
                            "Predicate expansion lost its ordered template members.",
                        ));
                    }
                    copied.extend(before.into_iter().zip(after).rev());
                }
                continue;
            }
            if same_object(&authored, &normalized) {
                continue;
            }
            if let Some(n) = normalized_node {
                if !same_kind(ast, &authored, n) {
                    return Err(Raised::value_error(
                        "Normalized row expression lost its authored context.",
                    ));
                }
                let a = node_key(&authored).expect("same_kind holds for nodes only");
                routes.entry(n).or_default().push(Route::new(
                    K::NormalizedExpression,
                    a,
                    n,
                    SourceEvidence::PredicateExpression(value.clone()),
                ));
            }
            let (before, after) = (_children(ast, &authored), _children(ast, &normalized));
            if before.len() != after.len() {
                return Err(Raised::value_error(
                    "Normalized row expression lost its ordered authored members.",
                ));
            }
            pending.extend(before.into_iter().zip(after).rev());
        }
    }
    Ok(routes)
}

/// The `nodes(root)` walk of `_normalization_source_routes`: every distinct node, preorder.
fn walk_nodes(ast: &Ast, root: FieldValue) -> Vec<NodeId> {
    let (mut pending, mut seen, mut out) = (vec![root], HashSet::new(), Vec::new());
    while let Some(value) = pending.pop() {
        if let Some(id) = ast_node(ast, &value) {
            if !seen.insert(id) {
                continue;
            }
            out.push(id);
        }
        pending.extend(_children(ast, &value).into_iter().rev());
    }
    out
}

/// py: `_project/project_sql_plan_source_maps.py:752`: compose generator/LET and predicate
/// normalization over exact source facts.
pub fn _normalization_source_routes(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    authored: &HashSet<NodeId>,
) -> Result<IndexMap<NodeId, Vec<Route>>, Raised> {
    use ProjectSQLSourceAssociationKind as K;
    let mut routes: IndexMap<NodeId, Vec<Route>> = IndexMap::new();
    let mut generators: HashMap<NodeId, SourceEvidence> = HashMap::new();
    let optional = |expression: Option<pietto_ast::ast_nodes::Expr>| {
        expression.map_or(FieldValue::Leaf, |e| FieldValue::Node(e.raw()))
    };
    let conditions: Vec<_> = plan
        .joins
        .iter()
        .map(|j| j.source.condition.clone())
        .collect();
    for r#use in plan.existence_generators() {
        let matched: Vec<_> = conditions
            .iter()
            .filter(|c| c.r#use.clause == r#use.clause)
            .collect();
        let [condition] = matched.as_slice() else {
            return Err(Raised::value_error(
                "ANY source mapping requires its one exact operative condition.",
            ));
        };
        let values: Vec<NodeId> = walk_nodes(ast, FieldValue::Node(r#use.clause.raw()))
            .into_iter()
            .chain(walk_nodes(ast, optional(condition.expression)))
            .collect();
        for value in values {
            if authored.contains(&value) {
                continue;
            }
            let previous = generators
                .entry(value)
                .or_insert_with(|| SourceEvidence::AnyUse(r#use.clone()));
            if !matches!(previous, SourceEvidence::AnyUse(p) if Arc::ptr_eq(p, &r#use)) {
                return Err(Raised::value_error(
                    "A generated ANY node cannot belong to two input occurrences.",
                ));
            }
            routes.entry(value).or_default().push(Route::new(
                K::AnyExpansion,
                r#use.expression.raw(),
                value,
                SourceEvidence::AnyUse(r#use.clone()),
            ));
        }
    }
    for trace in plan.scalar_existence_generators() {
        let actual: Vec<_> = plan
            .expressions
            .iter()
            .filter_map(|value| match value {
                row::ProjectSQLExpression::ProjectSQLAny(any)
                    if Arc::ptr_eq(&any.evidence.input.binding.origin, &trace) =>
                {
                    Some(any)
                }
                _ => None,
            })
            .collect();
        if actual.is_empty() {
            return Err(Raised::value_error(
                "Scalar ANY source mapping lost its actual operation.",
            ));
        }
        for operation in actual {
            let values: Vec<NodeId> = walk_nodes(ast, FieldValue::Node(trace.expression.raw()))
                .into_iter()
                .chain(walk_nodes(
                    ast,
                    FieldValue::Node(operation.expression.raw()),
                ))
                .collect();
            for value in values {
                if authored.contains(&value) {
                    continue;
                }
                generators.insert(value, SourceEvidence::AnyValue(trace.clone()));
                routes.entry(value).or_default().push(Route::new(
                    K::AnyValueExpansion,
                    trace.authored_expression.raw(),
                    value,
                    SourceEvidence::AnyValue(trace.clone()),
                ));
            }
        }
    }
    for (identity, values) in _predicate_source_routes(ast, plan)? {
        for route in values {
            if authored.contains(&route.node) {
                routes.entry(identity).or_default().push(route);
                continue;
            }
            let Some(r#use) = generators.get(&route.node) else {
                return Err(Raised::value_error(
                    "Predicate normalization lost its authored source or ANY bridge.",
                ));
            };
            let (kind, evidence) = match route.kind {
                K::PredicateCall => (K::GeneratedPredicateCall, route.evidence),
                K::PredicateArgument => (K::GeneratedPredicateArgument, route.evidence),
                _ => (
                    if matches!(r#use, SourceEvidence::AnyUse(_)) {
                        K::AnyExpansion
                    } else {
                        K::AnyValueExpansion
                    },
                    r#use.clone(),
                ),
            };
            let authored_any = match r#use {
                SourceEvidence::AnyUse(u) => u.expression.raw(),
                SourceEvidence::AnyValue(v) => v.authored_expression.raw(),
                _ => unreachable!("generators hold ANY uses and traces only"),
            };
            routes.entry(identity).or_default().push(Route::new(
                kind,
                authored_any,
                route.observed,
                evidence,
            ));
        }
    }
    Ok(routes)
}

/// py: `_project/project_sql_plan_source_maps.py:849`: keep each real HAVING alias use on
/// its actual expanded expression context.
pub fn _composition_source_routes(
    ast: &Ast,
    plan: &ProjectSQLPlan,
) -> Result<IndexMap<Arc<ProjectSQLPlanRef>, Vec<Route>>, Raised> {
    let mut expressions: HashMap<usize, HashMap<NodeId, &row::ProjectSQLExpression>> =
        HashMap::new();
    for value in &plan.expressions {
        expressions
            .entry(site_id(&value.site()))
            .or_default()
            .insert(expression_raw(value), value);
    }
    let mut routes: IndexMap<Arc<ProjectSQLPlanRef>, Vec<Route>> = IndexMap::new();
    let empty = HashMap::new();
    for site in &plan.expression_sites {
        let row::ProjectSQLSite::ProjectSQLAggregateSite(site) = site else {
            continue;
        };
        if site.role != row::ProjectSQLExpressionRole::Satisfying {
            continue;
        }
        let current = expressions.get(&site.py_id()).unwrap_or(&empty);
        for reference in &site.references {
            let Some(fact) = aggregation::reference_composition(reference) else {
                continue;
            };
            let authored = row::reference_expression(ast, reference)?;
            let leaves = aggregation::composition_references(ast, &fact);
            for node in row::scalar_nodes(ast, fact.expression, &leaves, &|_| false)? {
                let value = current
                    .get(&node.raw())
                    .filter(|value| expression_raw(value) == node.raw())
                    .ok_or_else(|| {
                        Raised::value_error("HAVING expansion lost its exact expression consumer")
                    })?;
                routes
                    .entry(value.r#ref().clone())
                    .or_default()
                    .push(Route::new(
                        ProjectSQLSourceAssociationKind::NormalizedExpression,
                        authored.raw(),
                        node.raw(),
                        SourceEvidence::Reference(reference.clone()),
                    ));
            }
        }
    }
    let inherit = |routes: &mut IndexMap<_, Vec<Route>>,
                   from: Option<&Arc<ProjectSQLPlanRef>>,
                   to: &Arc<ProjectSQLPlanRef>| {
        if let Some(inherited) = from
            .and_then(|from| routes.get(from))
            .filter(|v| !v.is_empty())
            .cloned()
        {
            routes.insert(to.clone(), inherited);
        }
    };
    for literal_site in &plan.literal_sites {
        inherit(
            &mut routes,
            literal_site.position.expression.as_ref(),
            &literal_site.r#ref,
        );
    }
    for slot in &plan.literal_slots {
        inherit(&mut routes, Some(&slot.site.r#ref), &slot.r#ref);
    }
    for value in &plan.fixed_envelope.values {
        inherit(&mut routes, Some(&value.slot.r#ref), &value.r#ref);
    }
    for r#use in &plan.bind_uses {
        inherit(&mut routes, Some(&r#use.expression), &r#use.r#ref);
    }
    Ok(routes)
}

/// py: `_project/project_sql_plan_source_maps.py:904`
pub fn source_tables(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    membership: &Membership,
) -> Result<_SourceTables, Raised> {
    let root = plan.scope.analysis_bundle.root();
    let attribution = &root.base_plan.attribution;
    let tables = _SourceTables {
        composition_routes: _composition_source_routes(ast, plan)?,
        predicate_routes: _normalization_source_routes(ast, plan, &membership.authored)?,
        members_by_node: membership.by_node.clone(),
        uses: plan
            .input_uses
            .iter()
            .map(|u| (u.r#ref.clone(), u.clone()))
            .collect(),
        sources: plan
            .sources
            .iter()
            .map(|s| (s.r#ref.clone(), s.clone()))
            .collect(),
        windows: plan
            .windows
            .iter()
            .map(|w| (w.r#ref.clone(), w.clone()))
            .collect(),
        declarations: attribution._declaration_occurrences.clone(),
        imports: attribution._imports_by_identity.clone(),
        exports: attribution._facades_by_identity.clone(),
        references: attribution._references_by_identity.clone(),
        references_by_node: attribution._references_by_site.clone(),
        provenance: attribution._provenance_by_reference.clone(),
    };
    // members_by_node is not counted: it is membership's, read once per call.
    index_entries(
        tables.composition_routes.len()
            + tables.predicate_routes.len()
            + tables.uses.len()
            + tables.sources.len()
            + tables.windows.len(),
    );
    Ok(tables)
}

thread_local! {
    static ENTRIES_INDEXED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The entries `source_tables` has built from its plan on this thread so far; the attribution's
/// lookups are the fact set's, built once per call, and the members are membership's: the work
/// count that tests compare at two project sizes (X1).
#[must_use]
pub fn source_entries_indexed() -> usize {
    ENTRIES_INDEXED.get()
}

fn index_entries(entries: usize) {
    ENTRIES_INDEXED.set(ENTRIES_INDEXED.get() + entries);
}

/// py: `_project/project_sql_plan_source_maps.py:939`
pub fn _one<T>(values: &[T]) -> Result<&T, Raised> {
    match values {
        [value] => Ok(value),
        _ => Err(Raised::value_error(
            "Source correspondence requires one exact retained attribution.",
        )),
    }
}

/// py: `_project/project_sql_plan_source_maps.py:947`: read original access hops and their
/// rooted request/facade AST objects.
///
/// shortcut: Python's generators run lazily; these walks run to completion first. A build
/// only consumes them whole; a verification of a hand-altered map may report STRUCTURE
/// where Python stopped earlier at SITES/ASSOCIATIONS. Upgrade if such maps become possible.
pub fn access_sites(
    path: &Arc<ProjectModuleOriginPath>,
    tables: &_SourceTables,
) -> Result<Vec<Route>, Raised> {
    use ProjectSQLSourceAssociationKind as K;
    let mut out = Vec::new();
    for hop in &path.hops {
        let imported = _one(
            tables
                .imports
                .get(&hop.import_occurrence)
                .map_or(&[][..], Vec::as_slice),
        )?;
        let exported = _one(
            tables
                .exports
                .get(&hop.facade_occurrence)
                .map_or(&[][..], Vec::as_slice),
        )?;
        let item = imported.request.source_item.raw();
        out.push(Route {
            path: Some(path.clone()),
            hop: Some(hop.clone()),
            ..Route::new(
                K::Import,
                item,
                item,
                SourceEvidence::Import(imported.clone()),
            )
        });
        let item = exported.entry.request.source_item.raw();
        out.push(Route {
            path: Some(path.clone()),
            hop: Some(hop.clone()),
            ..Route::new(
                K::Export,
                item,
                item,
                SourceEvidence::Facade(exported.clone()),
            )
        });
    }
    let declaration = tables
        .declarations
        .get(&path.target_occurrence)
        .ok_or_else(|| key_error("target_occurrence"))?;
    let definition = occ_def_raw(&declaration.definition);
    out.push(Route {
        path: Some(path.clone()),
        ..Route::new(
            K::ReferencedDeclaration,
            definition,
            definition,
            SourceEvidence::Declaration(declaration.clone()),
        )
    });
    Ok(out)
}

/// py: `_project/project_sql_plan_source_maps.py:980`
pub fn reference_sites(node: NodeId, tables: &_SourceTables) -> Result<Vec<Route>, Raised> {
    let mut out = Vec::new();
    for reference in tables.references_by_node.get(&node).into_iter().flatten() {
        if reference.site.raw() != node {
            return Err(Raised::value_error(
                "Reference attribution does not own this AST occurrence.",
            ));
        }
        for provenance in tables
            .provenance
            .get(&reference.identity)
            .into_iter()
            .flatten()
        {
            for path in &provenance.paths {
                for hop in &path.hops {
                    out.extend(access_sites(&hop.origin, tables)?);
                }
                if let Some(terminal) = &path.terminal_reference {
                    let terminal = tables
                        .references
                        .get(terminal)
                        .ok_or_else(|| key_error("terminal_reference"))?;
                    let site = terminal.site.raw();
                    if site != node {
                        out.push(Route::new(
                            ProjectSQLSourceAssociationKind::TypeReference,
                            site,
                            site,
                            SourceEvidence::ReferenceAttribution(terminal.clone()),
                        ));
                    }
                }
            }
        }
    }
    Ok(out)
}

/// py: `_project/project_sql_plan_source_maps.py:1002`
pub fn evidence_fields(origin: &ProjectSQLOrigin) -> Vec<Arc<ProjectRowField>> {
    match &origin.evidence {
        ProjectSQLOriginEvidence::ProjectIROutputFieldOccurrence(value) => {
            vec![value.evidence.clone()]
        }
        ProjectSQLOriginEvidence::ProjectRowField(value) => vec![value.clone()],
        _ => Vec::new(),
    }
}

const EXPRESSION_CLAUSES: &[NodeKind] = &[
    NodeKind::SelectItem,
    NodeKind::LetBinding,
    NodeKind::WhereClause,
    NodeKind::SatisfyingClause,
    NodeKind::QualifyClause,
    NodeKind::JoinOnClause,
    NodeKind::OrderItem,
];

/// py: `_project/project_sql_plan_source_maps.py:1011`: pure traversal of closed retained
/// witnesses, before any site allocation.
pub fn association_routes(
    ast: &Ast,
    origin: &ProjectSQLOrigin,
    tables: &_SourceTables,
) -> Result<Vec<Route>, Raised> {
    use ProjectSQLSourceAssociationKind as K;
    let mut out = Vec::new();
    let cause = cause_raw(&origin.cause);
    let evidence = SourceEvidence::Origin(origin.evidence.clone());
    match tables.predicate_routes.get(&cause) {
        Some(expanded) if !expanded.is_empty() => out.extend(expanded.iter().cloned()),
        _ => out.push(Route::new(K::Cause, cause, cause, evidence.clone())),
    }
    if let Subject::ProjectSQLPlanRef(subject) = &origin.subject {
        out.extend(
            tables
                .composition_routes
                .get(subject)
                .into_iter()
                .flatten()
                .cloned(),
        );
    }
    out.extend(reference_sites(cause, tables)?);
    if EXPRESSION_CLAUSES.contains(&ast.kind(cause)) {
        let node = node_field(ast, cause, "expression")?;
        if tables.members_by_node.contains_key(&node) {
            out.push(Route::new(
                K::ExpressionBody,
                node,
                node,
                SourceEvidence::Cause(origin.cause.clone()),
            ));
        }
    }
    for value in evidence_fields(origin) {
        if let Some(definition) = value.field_def {
            let field = SourceEvidence::RowField(value.clone());
            out.push(Route::new(
                K::FieldDeclaration,
                definition.raw(),
                definition.raw(),
                field.clone(),
            ));
            let type_expr = ast.get(definition).type_expr.raw();
            out.push(Route::new(K::TypeReference, type_expr, type_expr, field));
            out.extend(reference_sites(type_expr, tables)?);
        }
    }
    if let ProjectSQLOriginEvidence::ValueType(value) = &origin.evidence
        && let Some(node) = value.resolved_type.definition
    {
        out.push(Route::new(
            K::ReferencedDeclaration,
            node,
            node,
            evidence.clone(),
        ));
    }
    let subject = || match &origin.subject {
        Subject::ProjectSQLPlanRef(subject) => Ok(subject),
        Subject::ProjectSQLPlanScope(_) => Err(key_error("subject")),
    };
    if origin.role == R::InputUse {
        let r#use = tables
            .uses
            .get(subject()?)
            .ok_or_else(|| key_error("subject"))?;
        out.extend(access_sites(&r#use.origin_path, tables)?);
    }
    if origin.role == R::SourceDescriptor {
        let source = tables
            .sources
            .get(subject()?)
            .ok_or_else(|| key_error("subject"))?;
        let connector = source.connector.raw();
        out.push(Route::new(
            K::Connector,
            connector,
            connector,
            SourceEvidence::Source(source.clone()),
        ));
    }
    let (window, policy) = match &origin.evidence {
        ProjectSQLOriginEvidence::Witness5(WindowWitness::ProjectSQLWindow(window)) => {
            (Some(window.clone()), None)
        }
        ProjectSQLOriginEvidence::Witness5(WindowWitness::ProjectSQLWindowPolicy(policy)) => {
            let window = tables
                .windows
                .get(&policy.window)
                .ok_or_else(|| key_error("window"))?;
            (Some(window.clone()), Some(policy))
        }
        _ => (None, None),
    };
    if let Some(window) = &window
        && window.effective != window.authored
    {
        out.push(Route::new(
            K::EffectiveWindow,
            window.authored.raw(),
            window.effective.raw(),
            SourceEvidence::Window(window.clone()),
        ));
    }
    if let (Some(window), Some(policy)) = (window, policy) {
        if let Some(named) = &policy.named_use {
            let composed = &named.composed;
            let declaration = composed.target_template.declaration.raw();
            let base = SourceEvidence::NamedWindowBase(composed.base.clone());
            out.push(Route::new(
                K::NamedWindow,
                declaration,
                declaration,
                base.clone(),
            ));
            let reference = composed.base.reference.raw();
            out.push(Route::new(K::WindowComponent, reference, reference, base));
        }
        let spec = ast.get(ast.get(window.effective).spec);
        let mut components: Vec<NodeId> = spec.partition_by.iter().map(|e| e.raw()).collect();
        components.extend(spec.order_by.iter().map(|o| o.raw()));
        let frame = ast.get(spec.frame);
        for bound in [frame.start, frame.end].into_iter().flatten() {
            if let Some(offset) = ast.get(bound).offset {
                components.push(offset.raw());
            }
        }
        for node in components {
            out.push(Route::new(K::WindowComponent, node, node, evidence.clone()));
            for member in tables.members_by_node.get(&node).into_iter().flatten() {
                if ast.kind(member.container) == NodeKind::NamedWindowDeclaration {
                    out.push(Route::new(
                        K::NamedWindow,
                        member.container,
                        member.container,
                        evidence.clone(),
                    ));
                }
            }
        }
    }
    Ok(out)
}

/// py: `_project/project_sql_plan_source_maps.py:1103`: repeated mentions of one exact route
/// are not new association occurrences.
pub fn _routes(
    ast: &Ast,
    origin: &ProjectSQLOrigin,
    tables: &_SourceTables,
) -> Result<Vec<Route>, Raised> {
    let mut seen = HashSet::new();
    Ok(association_routes(ast, origin, tables)?
        .into_iter()
        .filter(|route| seen.insert(route.key()))
        .collect())
}

/// py: `_project/project_sql_plan_source_maps.py:1113`
pub fn _consumer(
    origin: &ProjectSQLOrigin,
    definitions: &HashMap<usize, Arc<ProjectSQLPlanRef>>,
) -> Result<Arc<ProjectSQLPlanRef>, Raised> {
    use LiteralWitness as W;
    match &origin.evidence {
        ProjectSQLOriginEvidence::Witness(witness) => Ok(match witness {
            W::ProjectSQLLiteralSite(site) => site.position.definition.clone(),
            W::ProjectSQLLiteralSlot(slot) => slot.site.position.definition.clone(),
            W::ProjectSQLFixedLiteralValue(value) => value.slot.site.position.definition.clone(),
            W::ProjectSQLBindUse(r#use) => r#use.slot.site.position.definition.clone(),
        }),
        _ => definitions
            .get(&origin.owner.py_id())
            .cloned()
            .ok_or_else(|| key_error("owner")),
    }
}

/// py: `_project/project_sql_plan_source_maps.py:1126`
pub fn _group<K: Hash + Eq + Clone, V: Clone>(
    domain: impl IntoIterator<Item = K>,
    values: &[V],
    key: impl Fn(&V) -> K,
) -> Result<IndexMap<K, Vec<V>>, Raised> {
    let mut groups: IndexMap<K, Vec<V>> = domain.into_iter().map(|k| (k, Vec::new())).collect();
    for value in values {
        groups
            .get_mut(&key(value))
            .ok_or_else(|| key_error("group"))?
            .push(value.clone());
    }
    Ok(groups)
}

/// py: `_project/project_sql_plan_source_maps.py:1133`
pub fn index_members(
    sources: &[Arc<ProjectSQLMappedSource>],
    sites: &[Arc<ProjectSQLSourceSite>],
    entries: &[Arc<ProjectSQLSourceMapEntry>],
    subjects: &[Arc<ProjectSQLMappedSubject>],
    associations: &[Arc<ProjectSQLSourceAssociation>],
    links: &[Arc<ProjectSQLSourceLink>],
    members: &Arc<Members>,
) -> Result<Arc<ProjectSQLSourceMapIndexes>, Raised> {
    let origin_map: IndexMap<_, _> = entries.iter().map(|e| (e.r#ref(), e.clone())).collect();
    let subject_map: IndexMap<_, _> = subjects
        .iter()
        .map(|s| (s.r#ref.clone(), s.clone()))
        .collect();
    Ok(Arc::new(ProjectSQLSourceMapIndexes {
        associations: _group(origin_map.keys().cloned(), associations, |a| {
            a.entry.r#ref()
        })?,
        by_site: _group(sites.iter().cloned(), associations, |a| a.site.clone())?,
        by_source: _group(sources.iter().cloned(), associations, |a| {
            a.site.source.clone()
        })?,
        occurrences: members.clone(),
        reverse: _group(members.keys().copied(), associations, |a| {
            (a.site.source.module.position, a.site.occurrence)
        })?,
        antecedents: _group(origin_map.keys().cloned(), links, |l| l.origin.r#ref())?,
        dependents: _group(
            subject_map.keys().cloned().chain(
                origin_map
                    .keys()
                    .map(|r| Subject::ProjectSQLPlanRef(r.clone())),
            ),
            links,
            |l| target_ref(&l.target),
        )?,
        origins: origin_map,
        subjects: subject_map,
    }))
}

/// py: `_project/project_sql_plan_source_maps.py:1158`
pub fn _build_map(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
) -> Result<Arc<ProjectSQLSourceMap>, Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan_requirements::calls::hit("maps._build_map");
    let plan = _require_plan(ast, verification)?;
    let membership = membership(ast, &plan)?;
    let tables = source_tables(ast, &plan, &membership)?;
    let mut sources = Vec::new();
    for (i, module) in membership.modules.iter().enumerate() {
        let parsed = module
            .parsed_input
            .clone()
            .expect("membership read every parsed input");
        sources.push(Arc::new(ProjectSQLMappedSource {
            position: i as i64,
            module: module.clone(),
            parsed,
        }));
    }
    let source_by_module: HashMap<usize, Arc<ProjectSQLMappedSource>> = sources
        .iter()
        .map(|s| (s.module.py_id(), s.clone()))
        .collect();
    let definitions: HashMap<usize, Arc<ProjectSQLPlanRef>> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (d.entry.owner().py_id(), d.r#ref.clone()))
        .collect();
    let mut entries = Vec::new();
    for (i, origin) in plan.origins.iter().enumerate() {
        let (nature, reason) = classify_origin(origin)?;
        entries.push(Arc::new(ProjectSQLSourceMapEntry {
            position: i as i64,
            original: origin.clone(),
            nature,
            generated_reason: reason,
            consuming_definition: _consumer(origin, &definitions)?,
        }));
    }
    let (mut sites, mut associations, mut legacy) = (Vec::new(), Vec::new(), Vec::new());
    let mut allocated: HashMap<(usize, NodeId, NodeId, usize), Arc<ProjectSQLSourceSite>> =
        HashMap::new();
    for entry in &entries {
        for route in _routes(ast, &entry.original, &tables)? {
            let candidates = tables
                .members_by_node
                .get(&route.node)
                .map_or(&[][..], Vec::as_slice);
            if candidates.is_empty() {
                return Err(Raised::value_error(
                    "Source association lost its required authored correspondence.",
                ));
            }
            for member in candidates {
                if member.node != route.node {
                    return Err(Raised::value_error(
                        "Source association has a foreign AST occurrence.",
                    ));
                }
                let key = (
                    member.module.py_id(),
                    route.node,
                    member.container,
                    member.declaration.as_ref().map_or(0, PyId::py_id),
                );
                let site = match allocated.get(&key) {
                    Some(site) => site.clone(),
                    None => {
                        let span = ast.node(route.node).span().cloned();
                        let site = Arc::new(ProjectSQLSourceSite {
                            position: sites.len() as i64,
                            source: source_by_module
                                .get(&member.module.py_id())
                                .ok_or_else(|| key_error("module"))?
                                .clone(),
                            occurrence: route.node,
                            container: member.container,
                            declaration: member.declaration.clone(),
                            location: allocate_position(
                                span.map(SpanOrSourceLocation::Span),
                                Some(route.node),
                            )?,
                        });
                        allocated.insert(key, site.clone());
                        sites.push(site.clone());
                        site
                    }
                };
                associations.push(Arc::new(ProjectSQLSourceAssociation {
                    position: associations.len() as i64,
                    entry: entry.clone(),
                    site,
                    kind: route.kind,
                    observed: route.observed,
                    evidence: route.evidence.clone(),
                    path: route.path.clone(),
                    hop: route.hop.clone(),
                }));
            }
        }
        for value in evidence_fields(&entry.original) {
            let position = value.provenance.as_ref().and_then(|p| p.location.clone());
            legacy.push(Arc::new(ProjectSQLLegacySourcePosition {
                position: legacy.len() as i64,
                entry: entry.clone(),
                field: value,
                location: allocate_position(
                    position.map(SpanOrSourceLocation::SourceLocation),
                    None,
                )?,
            }));
        }
    }
    let subjects: Vec<_> = _buckets(entries.iter().cloned(), |e| e.subject())
        .into_iter()
        .map(|(r#ref, origins)| Arc::new(ProjectSQLMappedSubject { r#ref, origins }))
        .collect();
    let by_subject: HashMap<Subject, Arc<ProjectSQLMappedSubject>> = subjects
        .iter()
        .map(|s| (s.r#ref.clone(), s.clone()))
        .collect();
    let by_origin: HashMap<Arc<ProjectSQLPlanRef>, Arc<ProjectSQLSourceMapEntry>> =
        entries.iter().map(|e| (e.r#ref(), e.clone())).collect();
    let mut links = Vec::new();
    for entry in &entries {
        for (ordinal, r#ref) in entry.original.antecedents.iter().enumerate() {
            let (kind, target) = endpoint(r#ref, &by_origin, &by_subject)?;
            links.push(Arc::new(ProjectSQLSourceLink {
                position: links.len() as i64,
                ordinal: ordinal as i64,
                origin: entry.clone(),
                kind,
                target,
            }));
        }
    }
    let indexes = index_members(
        &sources,
        &sites,
        &entries,
        &subjects,
        &associations,
        &links,
        &membership.members,
    )?;
    Ok(Arc::new(ProjectSQLSourceMap {
        source_verification: verification.clone(),
        literal_policy: verification.literal_policy,
        envelope: plan.fixed_envelope.clone(),
        diagnostics: plan.scope.completed.diagnostics.clone(),
        plan,
        sources,
        sites,
        entries,
        subjects,
        associations,
        legacy_positions: legacy,
        links,
        indexes,
        proven: Default::default(),
    }))
}

/// A link's endpoint kind and target for antecedent `ref`.
fn endpoint(
    r#ref: &Arc<ProjectSQLPlanRef>,
    by_origin: &HashMap<Arc<ProjectSQLPlanRef>, Arc<ProjectSQLSourceMapEntry>>,
    by_subject: &HashMap<Subject, Arc<ProjectSQLMappedSubject>>,
) -> Result<(ProjectSQLSourceEndpointKind, Target), Raised> {
    if r#ref.kind == ProjectSQLPlanRefKind::Origin {
        let entry = by_origin
            .get(r#ref)
            .ok_or_else(|| key_error("antecedent"))?;
        Ok((
            ProjectSQLSourceEndpointKind::Origin,
            Target::ProjectSQLSourceMapEntry(entry.clone()),
        ))
    } else {
        let subject = by_subject
            .get(&Subject::ProjectSQLPlanRef(r#ref.clone()))
            .ok_or_else(|| key_error("antecedent"))?;
        Ok((
            ProjectSQLSourceEndpointKind::Subject,
            Target::ProjectSQLMappedSubject(subject.clone()),
        ))
    }
}

/// py: `_project/project_sql_plan_source_maps.py:1289`
pub fn build_project_sql_source_map(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
) -> Result<Arc<ProjectSQLSourceMap>, Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan_requirements::calls::hit("maps.build_project_sql_source_map");
    _build_map(ast, verification).map_err(|raised| {
        if caught(&raised) {
            Raised::value_error(
                "Source-map construction requires complete original correspondence.",
            )
        } else {
            raised
        }
    })
}

/// py: `_project/project_sql_plan_source_maps.py:1300`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLSourceMapIssue {
    /// `PLAN`
    Plan,
    /// `ROOTS`
    Roots,
    /// `ORIGINS`
    Origins,
    /// `SITES`
    Sites,
    /// `ASSOCIATIONS`
    Associations,
    /// `POSITIONS`
    Positions,
    /// `LINKS`
    Links,
    /// `INDEXES`
    Indexes,
    /// `STRUCTURE`
    Structure,
}
impl ProjectSQLSourceMapIssue {
    pub const ALL: &'static [Self] = &[
        Self::Plan,
        Self::Roots,
        Self::Origins,
        Self::Sites,
        Self::Associations,
        Self::Positions,
        Self::Links,
        Self::Indexes,
        Self::Structure,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Plan => "plan_request",
            Self::Roots => "source_map_roots",
            Self::Origins => "origin_correspondence",
            Self::Sites => "authored_source_sites",
            Self::Associations => "source_associations",
            Self::Positions => "source_positions",
            Self::Links => "antecedent_endpoints",
            Self::Indexes => "source_map_indexes",
            Self::Structure => "source_map_structure",
        }
    }
}
impl PartialOrd for ProjectSQLSourceMapIssue {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLSourceMapIssue {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_source_maps.py:1312`
pub fn _same<T>(actual: &[Arc<T>], expected: &[Arc<T>]) -> bool {
    actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// py: `_project/project_sql_plan_source_maps.py:1320`
pub fn _same_members(actual: &[Arc<_Member>], expected: &[Arc<_Member>]) -> bool {
    actual.len() == expected.len()
        && actual.iter().zip(expected).all(|(a, b)| {
            Arc::ptr_eq(&a.module, &b.module)
                && a.node == b.node
                && a.container == b.container
                && match (&a.declaration, &b.declaration) {
                    (None, None) => true,
                    (Some(x), Some(y)) => Arc::ptr_eq(x, y),
                    _ => false,
                }
        })
}

/// One index of `ProjectSQLSourceMapIndexes` against its expected value: same keys in order
/// (identity, or the `(int, int)` value for `occurrences`/`reverse`) and values by `check`.
fn same_index<K: PartialEq, V>(
    actual: &IndexMap<K, V>,
    expected: &IndexMap<K, V>,
    check: impl Fn(&V, &V) -> bool,
) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|((key, value), (wanted, items))| key == wanted && check(value, items))
}

fn optional_ptr_eq<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => Arc::ptr_eq(x, y),
        _ => false,
    }
}

/// py: `_project/project_sql_plan_source_maps.py:1335`
pub fn _verify_map(
    ast: &Ast,
    product: &ProjectSQLSourceMap,
    verification: &Arc<ProjectSQLPlanVerification>,
) -> Result<Vec<ProjectSQLSourceMapIssue>, Raised> {
    use ProjectSQLSourceMapIssue as Issue;
    let plan = match _require_plan(ast, verification) {
        Ok(plan) => plan,
        Err(raised) if caught(&raised) => return Ok(vec![Issue::Plan]),
        Err(raised) => return Err(raised),
    };
    // shortcut: `product.diagnostics is not plan.diagnostics` compares the tuple's members by
    // identity (Rust copies the vector); upgrade if diagnostics become one shared record.
    if !Arc::ptr_eq(&product.source_verification, verification)
        || !Arc::ptr_eq(&product.plan, &plan)
        || product.literal_policy != verification.literal_policy
        || !optional_ptr_eq(&Some(product.envelope.clone()), &verification.envelope)
        || !_same(&product.diagnostics, &plan.scope.completed.diagnostics)
    {
        return Ok(vec![Issue::Roots]);
    }
    let membership = membership(ast, &plan)?;
    let tables = source_tables(ast, &plan, &membership)?;
    if product.sources.len() != membership.modules.len() {
        return Ok(vec![Issue::Roots]);
    }
    for (i, (source, module)) in product.sources.iter().zip(&membership.modules).enumerate() {
        if source.position != i as i64
            || !Arc::ptr_eq(&source.module, module)
            || !module
                .parsed_input
                .as_ref()
                .is_some_and(|parsed| Arc::ptr_eq(&source.parsed, parsed))
        {
            return Ok(vec![Issue::Roots]);
        }
    }
    let source_by_module: HashMap<usize, &Arc<ProjectSQLMappedSource>> = product
        .sources
        .iter()
        .map(|s| (s.module.py_id(), s))
        .collect();
    if product.entries.len() != plan.origins.len() {
        return Ok(vec![Issue::Origins]);
    }
    let definitions: HashMap<usize, Arc<ProjectSQLPlanRef>> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (d.entry.owner().py_id(), d.r#ref.clone()))
        .collect();
    for (i, (entry, origin)) in product.entries.iter().zip(&plan.origins).enumerate() {
        // Independent classification from the closed original-role taxonomy.
        let (nature, reason) = if SYNTAX_ROLES.contains(&origin.role) {
            (ProjectSQLSourceNature::SyntaxCorrespondence, None)
        } else if GENERATED_ROLES.contains(&origin.role) {
            (ProjectSQLSourceNature::Generated, Some(origin.role))
        } else {
            return Ok(vec![Issue::Origins]);
        };
        if entry.position != i as i64
            || !Arc::ptr_eq(&entry.original, origin)
            || entry.nature != nature
            || entry.generated_reason != reason
            || !Arc::ptr_eq(
                &entry.consuming_definition,
                &_consumer(origin, &definitions)?,
            )
        {
            return Ok(vec![Issue::Origins]);
        }
    }
    let index_error = || Raised::new("IndexError", "tuple index out of range");
    let mut site_keys: HashMap<(usize, NodeId, NodeId, usize), Arc<ProjectSQLSourceSite>> =
        HashMap::new();
    let (mut cursor, mut legacy_cursor) = (0_usize, 0_usize);
    for entry in &product.entries {
        for route in _routes(ast, &entry.original, &tables)? {
            let candidates = tables
                .members_by_node
                .get(&route.node)
                .map_or(&[][..], Vec::as_slice);
            if candidates.is_empty() {
                return Ok(vec![Issue::Sites]);
            }
            for member in candidates {
                let key = (
                    member.module.py_id(),
                    route.node,
                    member.container,
                    member.declaration.as_ref().map_or(0, PyId::py_id),
                );
                if !site_keys.contains_key(&key) {
                    let site = product.sites.get(site_keys.len()).ok_or_else(index_error)?;
                    let span = ast
                        .node(route.node)
                        .span()
                        .cloned()
                        .map(SpanOrSourceLocation::Span);
                    let source = source_by_module
                        .get(&member.module.py_id())
                        .ok_or_else(|| key_error("module"))?;
                    if site.position != site_keys.len() as i64
                        || !Arc::ptr_eq(&site.source, source)
                        || site.occurrence != route.node
                        || site.container != member.container
                        || !optional_ptr_eq(&site.declaration, &member.declaration)
                        || !_position_matches(&site.location, span.as_ref())?
                    {
                        return Ok(vec![Issue::Sites]);
                    }
                    site_keys.insert(key, site.clone());
                }
                let association = product.associations.get(cursor).ok_or_else(index_error)?;
                if association.position != cursor as i64
                    || !Arc::ptr_eq(&association.entry, entry)
                    || !Arc::ptr_eq(&association.site, &site_keys[&key])
                    || association.kind != route.kind
                    || association.observed != route.observed
                    || association.evidence.id() != route.evidence.id()
                    || !optional_ptr_eq(&association.path, &route.path)
                    || !optional_ptr_eq(&association.hop, &route.hop)
                {
                    return Ok(vec![Issue::Associations]);
                }
                cursor += 1;
            }
        }
        for value in evidence_fields(&entry.original) {
            let original = value
                .provenance
                .as_ref()
                .and_then(|p| p.location.clone())
                .map(SpanOrSourceLocation::SourceLocation);
            let legacy = product
                .legacy_positions
                .get(legacy_cursor)
                .ok_or_else(index_error)?;
            if legacy.position != legacy_cursor as i64
                || !Arc::ptr_eq(&legacy.entry, entry)
                || !Arc::ptr_eq(&legacy.field, &value)
                || !_position_matches(&legacy.location, original.as_ref())?
            {
                return Ok(vec![Issue::Positions]);
            }
            legacy_cursor += 1;
        }
    }
    if site_keys.len() != product.sites.len()
        || cursor != product.associations.len()
        || legacy_cursor != product.legacy_positions.len()
    {
        return Ok(vec![Issue::Associations]);
    }
    let grouped = _buckets(product.entries.iter().cloned(), |e| e.subject());
    if product.subjects.len() != grouped.len() {
        return Ok(vec![Issue::Links]);
    }
    for (subject, (r#ref, entries)) in product.subjects.iter().zip(&grouped) {
        if subject.r#ref != *r#ref || !_same(&subject.origins, entries) {
            return Ok(vec![Issue::Links]);
        }
    }
    let by_subject: HashMap<Subject, Arc<ProjectSQLMappedSubject>> = product
        .subjects
        .iter()
        .map(|s| (s.r#ref.clone(), s.clone()))
        .collect();
    let by_origin: HashMap<Arc<ProjectSQLPlanRef>, Arc<ProjectSQLSourceMapEntry>> = product
        .entries
        .iter()
        .map(|e| (e.r#ref(), e.clone()))
        .collect();
    let mut cursor = 0_usize;
    for entry in &product.entries {
        for (ordinal, r#ref) in entry.original.antecedents.iter().enumerate() {
            let link = product.links.get(cursor).ok_or_else(index_error)?;
            let (kind, target) = endpoint(r#ref, &by_origin, &by_subject)?;
            if link.position != cursor as i64
                || link.ordinal != ordinal as i64
                || !Arc::ptr_eq(&link.origin, entry)
                || link.kind != kind
                || link.target != target
            {
                return Ok(vec![Issue::Links]);
            }
            cursor += 1;
        }
    }
    if cursor != product.links.len() {
        return Ok(vec![Issue::Links]);
    }
    let expected = index_members(
        &product.sources,
        &product.sites,
        &product.entries,
        &product.subjects,
        &product.associations,
        &product.links,
        &membership.members,
    )?;
    let actual = &product.indexes;
    let same = same_index(&actual.origins, &expected.origins, Arc::ptr_eq)
        && same_index(&actual.subjects, &expected.subjects, Arc::ptr_eq)
        && same_index(&actual.associations, &expected.associations, |a, b| {
            _same(a, b)
        })
        && same_index(&actual.by_site, &expected.by_site, |a, b| _same(a, b))
        && same_index(&actual.by_source, &expected.by_source, |a, b| _same(a, b))
        // The same members (one call's membership) are the same index: the check is reflexive.
        && (Arc::ptr_eq(&actual.occurrences, &expected.occurrences)
            || same_index(&actual.occurrences, &expected.occurrences, |a, b| {
                _same_members(a, b)
            }))
        && same_index(&actual.reverse, &expected.reverse, |a, b| _same(a, b))
        && same_index(&actual.antecedents, &expected.antecedents, |a, b| {
            _same(a, b)
        })
        && same_index(&actual.dependents, &expected.dependents, |a, b| _same(a, b));
    Ok(if same {
        Vec::new()
    } else {
        vec![Issue::Indexes]
    })
}

/// py: `_project/project_sql_plan_source_maps.py:1544`
pub struct ProjectSQLSourceMapVerification {
    pub source_map: Arc<ProjectSQLSourceMap>,
    pub source_verification: Arc<ProjectSQLPlanVerification>,
    pub issues: Vec<ProjectSQLSourceMapIssue>,
}
impl ProjectSQLSourceMapVerification {
    /// py: line 1549 (`__post_init__`): the classes Python catches become STRUCTURE.
    pub fn new(
        ast: &Ast,
        source_map: &Arc<ProjectSQLSourceMap>,
        source_verification: &Arc<ProjectSQLPlanVerification>,
    ) -> Result<Self, Raised> {
        let own = Arc::ptr_eq(&source_map.source_verification, source_verification);
        let issues = issues_once(
            own.then_some(&source_map.proven),
            "project_sql_plan_source_maps._verify_map",
            || match _verify_map(ast, source_map, source_verification) {
                Err(raised) if caught(&raised) => Ok(vec![ProjectSQLSourceMapIssue::Structure]),
                checked => checked,
            },
        )?;
        Ok(Self {
            source_map: source_map.clone(),
            source_verification: source_verification.clone(),
            issues,
        })
    }
    /// py: line 1557
    pub fn verified(&self) -> bool {
        self.issues.is_empty()
    }
}

/// py: `_project/project_sql_plan_source_maps.py:1561`
pub fn verify_project_sql_source_map(
    ast: &Ast,
    source_map: &Arc<ProjectSQLSourceMap>,
    source_verification: &Arc<ProjectSQLPlanVerification>,
) -> Result<Arc<ProjectSQLSourceMapVerification>, Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan_requirements::calls::hit(
        "maps.verify_project_sql_source_map",
    );
    ProjectSQLSourceMapVerification::new(ast, source_map, source_verification).map(Arc::new)
}

/// py: `_project/project_sql_plan_source_maps.py:1570`
pub struct ProjectSQLSourceExplanation {
    pub root: Endpoint,
    pub transitive: bool,
    pub visited: Vec<Arc<ProjectSQLSourceMapEntry>>,
    pub origins: Vec<Arc<ProjectSQLSourceMapEntry>>,
    pub associations: Vec<Arc<ProjectSQLSourceAssociation>>,
    pub links: Vec<Arc<ProjectSQLSourceLink>>,
}

/// py: `_project/project_sql_plan_source_maps.py:1580`
pub struct ProjectSQLSourceMapInspection {
    pub verification: Arc<ProjectSQLSourceMapVerification>,
    pub source_map: Arc<ProjectSQLSourceMap>,
}

/// `(a.site.location.line, a.site.location.column)` and its end as exact pairs; a missing
/// coordinate is the `TypeError` Python's tuple comparison raises (sites are always complete).
fn site_range(a: &ProjectSQLSourceAssociation) -> Result<((i64, i64), (i64, i64)), Raised> {
    let l = &a.site.location;
    match (l.line, l.column, l.end_line, l.end_column) {
        (Some(line), Some(column), Some(end_line), Some(end_column)) => {
            Ok(((line, column), (end_line, end_column)))
        }
        _ => Err(Raised::new(
            "TypeError",
            "'<' not supported between instances of 'NoneType' and 'int'",
        )),
    }
}

impl ProjectSQLSourceMapInspection {
    /// py: line 1584
    pub fn portable(
        &self,
        ast: &Ast,
    ) -> Result<Arc<crate::_project::project_sql_plan_portable::ProjectSQLPlanPortable>, Raised>
    {
        crate::_project::project_sql_plan_portable::build_project_sql_plan_portable(
            ast,
            &self.verification.source_verification,
            None,
            Some(&self.verification),
            None,
        )
        .map_err(Raised::from)
    }
    /// py: line 1593 (`__post_init__`)
    pub fn new(
        ast: &Ast,
        verification: &Arc<ProjectSQLSourceMapVerification>,
    ) -> Result<Self, Raised> {
        let valid = verification.verified()
            && match verify_project_sql_source_map(
                ast,
                &verification.source_map,
                &verification.source_verification,
            ) {
                Ok(checked) => checked.verified(),
                Err(raised) if caught(&raised) => false,
                Err(raised) => return Err(raised),
            };
        if !valid {
            return Err(Raised::value_error(
                "Source-map inspection requires an exact current VERIFIED map.",
            ));
        }
        Ok(Self {
            verification: verification.clone(),
            source_map: verification.source_map.clone(),
        })
    }
    /// py: line 1611
    pub fn subject(&self, r#ref: &Subject) -> Result<Arc<ProjectSQLMappedSubject>, Raised> {
        self.source_map
            .indexes
            .subjects
            .get(r#ref)
            .cloned()
            .ok_or_else(|| Raised::value_error("Reference is not an owned source-map subject."))
    }
    /// py: line 1621
    pub fn origin(
        &self,
        r#ref: &Arc<ProjectSQLPlanRef>,
    ) -> Result<Arc<ProjectSQLSourceMapEntry>, Raised> {
        self.source_map
            .indexes
            .origins
            .get(r#ref)
            .cloned()
            .ok_or_else(|| Raised::value_error("Reference is not an owned source-map origin."))
    }
    /// py: line 1629
    pub fn _endpoint(&self, r#ref: &Subject) -> Result<Endpoint, Raised> {
        match r#ref {
            Subject::ProjectSQLPlanRef(origin) if origin.kind == ProjectSQLPlanRefKind::Origin => {
                Ok(Endpoint::ProjectSQLSourceMapEntry(self.origin(origin)?))
            }
            _ => Ok(Endpoint::ProjectSQLMappedSubject(self.subject(r#ref)?)),
        }
    }
    /// The endpoint's entries: itself, or a subject's origins.
    fn entries(endpoint: &Endpoint) -> Vec<Arc<ProjectSQLSourceMapEntry>> {
        match endpoint {
            Endpoint::ProjectSQLSourceMapEntry(entry) => vec![entry.clone()],
            Endpoint::ProjectSQLMappedSubject(subject) => subject.origins.clone(),
        }
    }
    /// `indexes.<map>[entry.ref]` for an entry the map owns.
    fn indexed<'a, V>(
        map: &'a IndexMap<Arc<ProjectSQLPlanRef>, Vec<V>>,
        entry: &ProjectSQLSourceMapEntry,
    ) -> Result<&'a [V], Raised> {
        map.get(&entry.r#ref())
            .map(Vec::as_slice)
            .ok_or_else(|| key_error("ref"))
    }
    /// py: line 1637
    pub fn associations(
        &self,
        r#ref: &Subject,
    ) -> Result<Vec<Arc<ProjectSQLSourceAssociation>>, Raised> {
        let mut out = Vec::new();
        for entry in Self::entries(&self._endpoint(r#ref)?) {
            out.extend_from_slice(Self::indexed(
                &self.source_map.indexes.associations,
                &entry,
            )?);
        }
        Ok(out)
    }
    /// py: line 1650
    pub fn antecedents(&self, r#ref: &Subject) -> Result<Vec<Arc<ProjectSQLSourceLink>>, Raised> {
        let mut out = Vec::new();
        for entry in Self::entries(&self._endpoint(r#ref)?) {
            out.extend_from_slice(Self::indexed(&self.source_map.indexes.antecedents, &entry)?);
        }
        Ok(out)
    }
    /// py: line 1663
    pub fn dependents(&self, r#ref: &Subject) -> Result<Vec<Arc<ProjectSQLSourceLink>>, Raised> {
        let key = match self._endpoint(r#ref)? {
            Endpoint::ProjectSQLSourceMapEntry(entry) => Subject::ProjectSQLPlanRef(entry.r#ref()),
            Endpoint::ProjectSQLMappedSubject(subject) => subject.r#ref.clone(),
        };
        self.source_map
            .indexes
            .dependents
            .get(&key)
            .cloned()
            .ok_or_else(|| key_error("ref"))
    }
    /// py: line 1667
    pub fn _source(&self, source: &Arc<ProjectSQLMappedSource>) -> Result<(), Raised> {
        if self
            .source_map
            .sources
            .iter()
            .any(|item| Arc::ptr_eq(item, source))
        {
            Ok(())
        } else {
            Err(Raised::value_error(
                "Source does not belong to this exact source map.",
            ))
        }
    }
    /// py: line 1673
    pub fn reverse(
        &self,
        source: &Arc<ProjectSQLMappedSource>,
        occurrence: NodeId,
    ) -> Result<Vec<Arc<ProjectSQLSourceAssociation>>, Raised> {
        self._source(source)?;
        let key = (source.module.position, occurrence);
        let members = self
            .source_map
            .indexes
            .occurrences
            .get(&key)
            .map_or(&[][..], Vec::as_slice);
        if members.is_empty()
            || members
                .iter()
                .any(|m| m.node != occurrence || !Arc::ptr_eq(&m.module, &source.module))
        {
            return Err(Raised::value_error(
                "Occurrence is not authored in this exact retained source.",
            ));
        }
        self.source_map
            .indexes
            .reverse
            .get(&key)
            .cloned()
            .ok_or_else(|| key_error("occurrence"))
    }
    /// py: line 1689
    pub fn _point(line: i64, column: i64) -> Result<(i64, i64), Raised> {
        if line < 1 || column < 1 {
            return Err(Raised::value_error(
                "Position queries require positive exact parser coordinates.",
            ));
        }
        Ok((line, column))
    }
    /// The associations of `source`, in map order.
    fn of_source(
        &self,
        source: &Arc<ProjectSQLMappedSource>,
    ) -> Result<&[Arc<ProjectSQLSourceAssociation>], Raised> {
        self.source_map
            .indexes
            .by_source
            .get(source)
            .map(Vec::as_slice)
            .ok_or_else(|| key_error("source"))
    }
    /// py: line 1696
    pub fn at(
        &self,
        source: &Arc<ProjectSQLMappedSource>,
        line: i64,
        column: i64,
    ) -> Result<Vec<Arc<ProjectSQLSourceAssociation>>, Raised> {
        self._source(source)?;
        let point = Self::_point(line, column)?;
        let mut out = Vec::new();
        for a in self.of_source(source)? {
            let (start, end) = site_range(a)?;
            if start <= point && point < end {
                out.push(a.clone());
            }
        }
        Ok(out)
    }
    /// py: line 1709
    pub fn overlapping(
        &self,
        source: &Arc<ProjectSQLMappedSource>,
        start: (i64, i64),
        end: (i64, i64),
    ) -> Result<Vec<Arc<ProjectSQLSourceAssociation>>, Raised> {
        self._source(source)?;
        let (low, high) = (Self::_point(start.0, start.1)?, Self::_point(end.0, end.1)?);
        if high < low {
            return Err(Raised::value_error("Range ends before its start."));
        }
        let mut out = Vec::new();
        if low == high {
            return Ok(out);
        }
        for a in self.of_source(source)? {
            let (first, last) = site_range(a)?;
            if first < high && low < last {
                out.push(a.clone());
            }
        }
        Ok(out)
    }
    /// py: line 1737
    pub fn explain(
        &self,
        r#ref: &Subject,
        transitive: bool,
        provenance: Option<ProjectSQLOriginProvenance>,
    ) -> Result<Arc<ProjectSQLSourceExplanation>, Raised> {
        let endpoint = self._endpoint(r#ref)?;
        let mut pending = Self::entries(&endpoint);
        let mut visited: HashSet<Arc<ProjectSQLPlanRef>> = HashSet::new();
        while let Some(entry) = pending.pop() {
            if !visited.insert(entry.r#ref()) {
                continue;
            }
            if transitive {
                for link in Self::indexed(&self.source_map.indexes.antecedents, &entry)? {
                    match &link.target {
                        Target::ProjectSQLSourceMapEntry(target) => pending.push(target.clone()),
                        Target::ProjectSQLMappedSubject(subject) => {
                            pending.extend(subject.origins.iter().cloned())
                        }
                    }
                }
            }
        }
        let ordered: Vec<_> = self
            .source_map
            .entries
            .iter()
            .filter(|entry| visited.contains(&entry.r#ref()))
            .cloned()
            .collect();
        let selected: Vec<_> = ordered
            .iter()
            .filter(|entry| provenance.is_none_or(|p| entry.original.provenance == p))
            .cloned()
            .collect();
        let mut associations = Vec::new();
        for entry in &selected {
            associations
                .extend_from_slice(Self::indexed(&self.source_map.indexes.associations, entry)?);
        }
        let mut links = Vec::new();
        for entry in &ordered {
            links.extend_from_slice(Self::indexed(&self.source_map.indexes.antecedents, entry)?);
        }
        Ok(Arc::new(ProjectSQLSourceExplanation {
            root: endpoint,
            transitive,
            visited: ordered,
            origins: selected,
            associations,
            links,
        }))
    }
}

/// py: `_project/project_sql_plan_source_maps.py:1796`
pub fn inspect_project_sql_source_map(
    ast: &Ast,
    verification: &Arc<ProjectSQLSourceMapVerification>,
) -> Result<Arc<ProjectSQLSourceMapInspection>, Raised> {
    ProjectSQLSourceMapInspection::new(ast, verification).map(Arc::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pietto_ast::ast_nodes::Span;
    use pietto_diag::errors::SourceLocation;

    fn span(line: u32, column: u32, end_line: u32, end_column: u32) -> SpanOrSourceLocation {
        SpanOrSourceLocation::Span(Span {
            path: Some(std::sync::Arc::new("m.pt".into())),
            line,
            column,
            end_line,
            end_column,
            occurrence: 0,
        })
    }

    #[test]
    fn known_nodes_are_every_node_class_but_constant_def() {
        // No check block and no model reaches a plan: a project's module scripts leave them out. Nor
        // do the keys of `total(m, by k)`, which only a model's measure takes.
        let expected: Vec<NodeKind> = NodeKind::ALL
            .iter()
            .copied()
            .filter(|kind| {
                !matches!(
                    kind,
                    NodeKind::ConstantDef
                        | NodeKind::CheckRuleDef
                        | NodeKind::ModelDef
                        | NodeKind::ModelPathDef
                        | NodeKind::ModelMemberDef
                        | NodeKind::CallKeys
                        | NodeKind::AuthoredWindowFrame
                        | NodeKind::WindowFrameBound
                )
            })
            .collect();
        let mut known = _KNOWN_NODES.to_vec();
        known.sort();
        let mut expected = expected;
        expected.sort();
        assert_eq!(known, expected);
    }

    #[test]
    fn positions_follow_python_coordinates() {
        let none = allocate_position(None, None).unwrap();
        assert_eq!(
            none.availability,
            ProjectSQLPositionAvailability::Unavailable
        );
        assert_eq!((none.line, none.end_column), (None, None));
        assert!(_position_matches(&none, None).unwrap());

        let full = allocate_position(Some(span(2, 3, 2, 9)), None).unwrap();
        assert_eq!(full.availability, ProjectSQLPositionAvailability::Complete);
        assert_eq!(
            full.path.as_ref().and_then(pyvalue::PyStr::as_str),
            Some("m.pt")
        );
        assert_eq!(
            (full.line, full.column, full.end_line, full.end_column),
            (Some(2), Some(3), Some(2), Some(9))
        );
        assert!(_position_matches(&full, Some(&span(2, 3, 2, 9))).unwrap());
        assert!(!_position_matches(&full, Some(&span(2, 3, 2, 8))).unwrap());
        assert!(!_position_matches(&full, None).unwrap());

        let location = Arc::new(SourceLocation::new(None, 4, 1, None, None));
        let partial = allocate_position(
            Some(SpanOrSourceLocation::SourceLocation(location.clone())),
            None,
        )
        .unwrap();
        assert_eq!(
            partial.availability,
            ProjectSQLPositionAvailability::Partial
        );
        let same = SpanOrSourceLocation::SourceLocation(location);
        assert!(_position_matches(&partial, Some(&same)).unwrap());
        let copy = SpanOrSourceLocation::SourceLocation(Arc::new(SourceLocation::new(
            None, 4, 1, None, None,
        )));
        assert!(
            !_position_matches(&partial, Some(&copy)).unwrap(),
            "identity, not value"
        );

        let message = |location| _coordinates(Some(&location)).unwrap_err().message;
        assert_eq!(
            message(span(0, 1, 1, 2)),
            "Source coordinates require positive exact integers."
        );
        assert_eq!(
            message(span(3, 1, 2, 9)),
            "Source range ends before its start."
        );
        assert_eq!(
            message(span(3, 5, 3, 4)),
            "Source range ends before its start."
        );
        let bad_end = SpanOrSourceLocation::SourceLocation(Arc::new(SourceLocation::new(
            None,
            1,
            1,
            Some(0),
            None,
        )));
        assert_eq!(
            message(bad_end),
            "Source end coordinates require exact integers or original absence."
        );
        let no_line_end = SpanOrSourceLocation::SourceLocation(Arc::new(SourceLocation::new(
            None,
            1,
            1,
            None,
            Some(1),
        )));
        assert!(
            _coordinates(Some(&no_line_end)).is_ok(),
            "only a complete end is ordered"
        );
    }

    #[test]
    fn groups_keep_domain_order_and_refuse_foreign_keys() {
        let grouped = _group([3, 1, 2], &[1, 3, 3], |v| *v).unwrap();
        assert_eq!(
            grouped.into_iter().collect::<Vec<_>>(),
            vec![(3, vec![3, 3]), (1, vec![1]), (2, vec![])]
        );
        assert_eq!(_group([1], &[2], |v| *v).unwrap_err().class, "KeyError");
        let buckets = _buckets([5, 4, 5], |v| *v);
        assert_eq!(
            buckets.into_iter().collect::<Vec<_>>(),
            vec![(5, vec![5, 5]), (4, vec![4])]
        );
        assert_eq!(_one(&[1, 2]).unwrap_err().class, "ValueError");
        assert_eq!(_one(&[7]).unwrap(), &7);
    }
}
