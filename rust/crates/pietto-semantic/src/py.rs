//! Placeholders of this crate's generated skeleton (tools/skeleton): Python types with no Rust
//! mapping yet (`Any`, `object`, third-party types), the anonymous unions, and names from crates
//! that are not ported yet (`unported::<module>::<Name>`: swap the path for the real crate once it
//! lands; the name is the same) or that sit above this crate (`upward`: crate-dag section 4).
#![allow(
    non_camel_case_types,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)]

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AggregateWindowComputationOrWindowComputationUnsupported {
    AggregateWindowComputation(
        std::sync::Arc<crate::semantic::window_semantics::AggregateWindowComputation>,
    ),
    WindowComputationUnsupported(
        std::sync::Arc<crate::semantic::window_semantics::WindowComputationUnsupported>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AsofFormOrAsofRefusal {
    AsofForm(std::sync::Arc<crate::_asof_join::AsofForm>),
    AsofRefusal(std::sync::Arc<crate::_asof_join::AsofRefusal>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BinaryExprOrComparisonExpr {
    BinaryExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::BinaryExpr>),
    ComparisonExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ComparisonExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ComparisonExprOrBetweenExprOrMembershipExpr {
    ComparisonExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ComparisonExpr>),
    BetweenExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::BetweenExpr>),
    MembershipExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::MembershipExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ComposedNamedWindowUseOrNamedWindowUseResolutionFailure {
    ComposedNamedWindowUse(
        std::sync::Arc<crate::semantic::window_semantics::ComposedNamedWindowUse>,
    ),
    NamedWindowUseResolutionFailure(
        std::sync::Arc<crate::semantic::window_semantics::NamedWindowUseResolutionFailure>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ConstraintDefOrDeriveDef {
    ConstraintDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ConstraintDef>),
    DeriveDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DeriveDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DerivedRelationOrSetRelationDef {
    DerivedRelation(crate::semantic::let_bindings::DerivedRelation),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DerivedRelationOrSetRelationDefEtc85880b {
    DerivedRelation(crate::semantic::let_bindings::DerivedRelation),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
    ValuesRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesRelationDef>),
    TableFunctionRelationDef(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DerivedRelationOrSetRelationDefOrValuesRelationDef {
    DerivedRelation(crate::semantic::let_bindings::DerivedRelation),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
    ValuesRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesRelationDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DiagnosticOrJoinFieldRef {
    Diagnostic(std::sync::Arc<pietto_diag::errors::Diagnostic>),
    JoinFieldRef(std::sync::Arc<crate::semantic::model::JoinFieldRef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ExcludedFrameMembershipViewOrPeerGroupConstructionFailure {
    ExcludedFrameMembershipView(
        std::sync::Arc<crate::semantic::window_semantics::ExcludedFrameMembershipView>,
    ),
    PeerGroupConstructionFailure(
        std::sync::Arc<crate::semantic::window_semantics::PeerGroupConstructionFailure>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FrameValueWindowComputationOrWindowComputationUnsupported {
    FrameValueWindowComputation(
        std::sync::Arc<crate::semantic::window_semantics::FrameValueWindowComputation>,
    ),
    WindowComputationUnsupported(
        std::sync::Arc<crate::semantic::window_semantics::WindowComputationUnsupported>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FrameValueWindowSemanticFactOrWindowExpressionUnsupported {
    FrameValueWindowSemanticFact(
        std::sync::Arc<crate::semantic::window_semantics::FrameValueWindowSemanticFact>,
    ),
    WindowExpressionUnsupported(
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionUnsupported>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FromClauseOrJoinClauseOrAnyExpr {
    FromClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>),
    JoinClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>),
    AnyExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AnyExpr>),
}

#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub enum IntOrFloat {
    Int(i64),
    Float(f64),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum JoinClauseOrAnyExprOrCallExpr {
    JoinClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>),
    AnyExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AnyExpr>),
    CallExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum JoinFieldRefOrList {
    JoinFieldRef(std::sync::Arc<crate::semantic::model::JoinFieldRef>),
    List(Vec<std::sync::Arc<crate::semantic::model::JoinFieldRef>>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum JoinFilterClauseOrWhereClause {
    JoinFilterClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinFilterClause>),
    WhereClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WhereClause>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LetBindingOrSelectItem {
    LetBinding(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>),
    SelectItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LiteralExprOrParameterRefExpr {
    LiteralExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LiteralExpr>),
    ParameterRefExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ParameterRefExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NameExprOrDottedNameExpr {
    NameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NameExpr>),
    DottedNameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr {
    NameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NameExpr>),
    DottedNameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>),
    LiteralExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LiteralExpr>),
    ParameterRefExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ParameterRefExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NamedWindowOccurrenceOrWindowUseOccurrence {
    NamedWindowOccurrence(std::sync::Arc<crate::semantic::window_semantics::NamedWindowOccurrence>),
    WindowUseOccurrence(std::sync::Arc<crate::semantic::window_semantics::WindowUseOccurrence>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NamedWindowResolutionFailureOrNamedWindowUseResolutionFailure {
    NamedWindowResolutionFailure(
        std::sync::Arc<crate::semantic::window_semantics::NamedWindowResolutionFailure>,
    ),
    NamedWindowUseResolutionFailure(
        std::sync::Arc<crate::semantic::window_semantics::NamedWindowUseResolutionFailure>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NavigationWindowComputationOrWindowComputationUnsupported {
    NavigationWindowComputation(
        std::sync::Arc<crate::semantic::window_semantics::NavigationWindowComputation>,
    ),
    WindowComputationUnsupported(
        std::sync::Arc<crate::semantic::window_semantics::WindowComputationUnsupported>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NavigationWindowSemanticFactOrWindowExpressionUnsupported {
    NavigationWindowSemanticFact(
        std::sync::Arc<crate::semantic::window_semantics::NavigationWindowSemanticFact>,
    ),
    WindowExpressionUnsupported(
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionUnsupported>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PeerGroupPartitionOrPeerGroupConstructionFailure {
    PeerGroupPartition(std::sync::Arc<crate::semantic::window_semantics::PeerGroupPartition>),
    PeerGroupConstructionFailure(
        std::sync::Arc<crate::semantic::window_semantics::PeerGroupConstructionFailure>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RangeFrameLogicalViewOrRangeOffsetOrderingFailure {
    RangeFrameLogicalView(std::sync::Arc<crate::semantic::window_semantics::RangeFrameLogicalView>),
    RangeOffsetOrderingFailure(
        std::sync::Arc<crate::semantic::window_semantics::RangeOffsetOrderingFailure>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RelationDefinitionOrDiagnostic {
    RelationDefinition(crate::semantic::relations::RelationDefinition),
    Diagnostic(std::sync::Arc<pietto_diag::errors::Diagnostic>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure {
    ResolvedNamedWindowNamespace(
        std::sync::Arc<crate::semantic::window_semantics::ResolvedNamedWindowNamespace>,
    ),
    NamedWindowResolutionFailure(
        std::sync::Arc<crate::semantic::window_semantics::NamedWindowResolutionFailure>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ResolvedTypeOrStr {
    ResolvedType(std::sync::Arc<crate::semantic::model::ResolvedType>),
    Str(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShapeDefOrRowSchema {
    ShapeDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ShapeDef>),
    RowSchema(std::sync::Arc<crate::semantic::model::RowSchema>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SourceDefOrTableDefOrQueryDef {
    SourceDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>),
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SourceLocationOrSpan {
    SourceLocation(std::sync::Arc<pietto_diag::errors::SourceLocation>),
    Span(pietto_ast::ast_nodes::Span),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StrOrInt {
    Str(String),
    Int(i64),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StrOrValueType {
    Str(String),
    ValueType(std::sync::Arc<crate::semantic::model::ValueType>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TableDefOrQueryDef {
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TableDefOrQueryDefOrSelectBody {
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SelectBody(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectBody>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TableDefOrQueryDefOrSetRelationDef {
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum UnaryExprOrBinaryExprEtc98ae76 {
    UnaryExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::UnaryExpr>),
    BinaryExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::BinaryExpr>),
    ComparisonExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ComparisonExpr>),
    BetweenExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::BetweenExpr>),
    ConditionalExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ConditionalExpr>),
    MembershipExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::MembershipExpr>),
    RelationMembershipExpr(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::RelationMembershipExpr>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum UniqueDefOrIndexDef {
    UniqueDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::UniqueDef>),
    IndexDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::IndexDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ValidatedFrameOrValidatedFrameNotApplicable {
    ValidatedFrame(std::sync::Arc<crate::semantic::window_semantics::ValidatedFrame>),
    ValidatedFrameNotApplicable(
        std::sync::Arc<crate::semantic::window_semantics::ValidatedFrameNotApplicable>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ValidatedWindowSpecificationOrWindowSpecificationValidationFailureEtcc2b734 {
    ValidatedWindowSpecification(
        std::sync::Arc<crate::semantic::window_semantics::ValidatedWindowSpecification>,
    ),
    WindowSpecificationValidationFailure(
        std::sync::Arc<crate::semantic::window_semantics::WindowSpecificationValidationFailure>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ValueTypeOrDiagnostic {
    ValueType(std::sync::Arc<crate::semantic::model::ValueType>),
    Diagnostic(std::sync::Arc<pietto_diag::errors::Diagnostic>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WindowComputationAnalysisOrAggregateWindowComputationEtc306895 {
    WindowComputationAnalysis(
        std::sync::Arc<crate::semantic::window_semantics::WindowComputationAnalysis>,
    ),
    AggregateWindowComputation(
        std::sync::Arc<crate::semantic::window_semantics::AggregateWindowComputation>,
    ),
    WindowComputationUnsupported(
        std::sync::Arc<crate::semantic::window_semantics::WindowComputationUnsupported>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WindowExpressionAnalysisOrAggregateWindowAnalysis {
    WindowExpressionAnalysis(
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionAnalysis>,
    ),
    AggregateWindowAnalysis(
        std::sync::Arc<crate::semantic::window_semantics::AggregateWindowAnalysis>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WindowExpressionAnalysisOrAggregateWindowAnalysisEtc25bfe4 {
    WindowExpressionAnalysis(
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionAnalysis>,
    ),
    AggregateWindowAnalysis(
        std::sync::Arc<crate::semantic::window_semantics::AggregateWindowAnalysis>,
    ),
    WindowExpressionUnsupported(
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionUnsupported>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WindowExpressionAnalysisOrAggregateWindowAnalysisEtcddcd29 {
    WindowExpressionAnalysis(
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionAnalysis>,
    ),
    AggregateWindowAnalysis(
        std::sync::Arc<crate::semantic::window_semantics::AggregateWindowAnalysis>,
    ),
    WindowComputationAnalysis(
        std::sync::Arc<crate::semantic::window_semantics::WindowComputationAnalysis>,
    ),
    AggregateWindowComputation(
        std::sync::Arc<crate::semantic::window_semantics::AggregateWindowComputation>,
    ),
}

/// Python `Any`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Any;

/// Python `ContextvarsContextVar`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContextvarsContextVar;

/// Python `DatetimeDate`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DatetimeDate;

/// Python `Object`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Object;

/// Python `Range`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Range;

/// Python `RePattern`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RePattern;

/// Python `T`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct T;

/// Python `Type`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Type;

pub mod unported {
    pub mod errors {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Copy, Default)]
        pub struct Diagnostic;
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Copy, Default)]
        pub struct Severity;
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Copy, Default)]
        pub struct SourceLocation;
    }
    pub mod semantic {
        pub mod extension_catalog_pure_boundary {
            #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Copy, Default)]
            pub struct ExtensionCatalogPureDocument;
        }
    }
}

/// `node.span` of any `ast_nodes.Node`.
pub fn span(
    ast: &pietto_ast::ast_nodes::Ast,
    raw: pietto_ast::ast_nodes::NodeId,
) -> &pietto_ast::ast_nodes::Span {
    ast.node(raw).span().expect("an ast_nodes Node has a span")
}

/// `SourceLocation(path=span.path, line=span.line, column=span.column, end_line=span.end_line, end_column=span.end_column)`
pub fn location(
    span: &pietto_ast::ast_nodes::Span,
) -> std::sync::Arc<pietto_diag::errors::SourceLocation> {
    std::sync::Arc::new(pietto_diag::errors::SourceLocation::new(
        span.path.as_deref().cloned(),
        i64::from(span.line),
        i64::from(span.column),
        Some(i64::from(span.end_line)),
        Some(i64::from(span.end_column)),
    ))
}

/// `Diagnostic(code=code, severity=severity, message=message, location=<span>, suggestion=suggestion)`
pub fn diagnostic(
    span: &pietto_ast::ast_nodes::Span,
    code: &str,
    severity: pietto_diag::errors::Severity,
    message: impl Into<pyvalue::PyStr>,
    suggestion: Option<String>,
) -> pietto_diag::errors::Diagnostic {
    let suggestion = suggestion.map(pyvalue::PyStr::from);
    pietto_diag::errors::Diagnostic::new(code, severity, message, location(span), suggestion)
}

impl SourceDefOrTableDefOrQueryDef {
    /// The node's identity.
    #[must_use]
    pub fn raw(&self) -> pietto_ast::ast_nodes::NodeId {
        match self {
            Self::SourceDef(id) => id.raw(),
            Self::TableDef(id) => id.raw(),
            Self::QueryDef(id) => id.raw(),
        }
    }
}

impl TableDefOrQueryDef {
    /// The node's identity.
    pub fn raw(self) -> pietto_ast::ast_nodes::NodeId {
        match self {
            Self::TableDef(id) => id.raw(),
            Self::QueryDef(id) => id.raw(),
        }
    }

    /// `definition` when it is a `TableDef` or `QueryDef`.
    pub fn of(definition: pietto_ast::ast_nodes::Definition) -> Option<Self> {
        match definition {
            pietto_ast::ast_nodes::Definition::TableDef(id) => Some(Self::TableDef(id)),
            pietto_ast::ast_nodes::Definition::QueryDef(id) => Some(Self::QueryDef(id)),
            _ => None,
        }
    }
}

impl From<&NameExprOrDottedNameExpr> for pietto_ast::ast_nodes::NameOrDotted {
    fn from(leaf: &NameExprOrDottedNameExpr) -> Self {
        match *leaf {
            NameExprOrDottedNameExpr::NameExpr(id) => Self::NameExpr(id),
            NameExprOrDottedNameExpr::DottedNameExpr(id) => Self::DottedNameExpr(id),
        }
    }
}
