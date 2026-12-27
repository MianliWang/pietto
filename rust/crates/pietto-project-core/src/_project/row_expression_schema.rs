//! Mirror of `pietto._project.row_expression_schema` (`src/pietto/_project/row_expression_schema.py`, 575 lines; Pietto 191f0eed).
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

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Expr, FieldDef, Id, NameOrDotted, NodeKind};
use pietto_diag::errors::SourceLocation;
use pietto_semantic::semantic::aggregates::{child_expressions, list_generator_of};
use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueType, ValueTypeKind};

use crate::_project::model::{
    ProjectRelationRowSchemaState, ProjectRelationRowSchemaStatus, ProjectResolvedType,
    ProjectResolvedTypeKind, ProjectRowFieldNullability, ProjectRowSchema, ProjectSymbol,
    ProjectSymbolKind,
};
use crate::_project::project_values::expression_span;

/// py: `_project/row_expression_schema.py:44`
pub const _PROJECT_BUILTIN_TYPE_NAMES: &[&str] = &[
    "Any",
    "Bool",
    "Bytes",
    "Date",
    "Decimal",
    "Duration",
    "Float",
    "Instant",
    "Int",
    "Json",
    "Text",
    "Timestamp",
    "UUID",
];

/// py: `_project/row_expression_schema.py:59`
pub const _SEMANTIC_AGGREGATE_NAMES: &[&str] = &[
    "count",
    "count_distinct",
    "sum",
    "avg",
    "min",
    "max",
    "stddev",
    "variance",
    "pvariance",
    "pstdev",
    "median",
    "quantile",
    "first",
    "last",
];

/// py: `_project/row_expression_schema.py:79`
pub const _KNOWN_EXPRESSIONS: &[NodeKind] = &[
    NodeKind::LiteralExpr,
    NodeKind::NameExpr,
    NodeKind::DottedNameExpr,
    NodeKind::CallExpr,
    NodeKind::UnaryExpr,
    NodeKind::ConditionalExpr,
    NodeKind::MembershipExpr,
    NodeKind::AnyExpr,
    NodeKind::RelationExistsExpr,
    NodeKind::RelationScalarExpr,
    NodeKind::RelationMembershipExpr,
    NodeKind::CastExpr,
    NodeKind::BinaryExpr,
    NodeKind::ComparisonExpr,
    NodeKind::BetweenExpr,
    NodeKind::IsNullExpr,
    NodeKind::WindowExpr,
    NodeKind::ParameterRefExpr,
    NodeKind::CapturedFieldExpr,
    NodeKind::GeneratorExpr,
];

/// py: `_project/row_expression_schema.py:105`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectExpressionSchemaStatus {
    /// `CONCRETE`
    Concrete,
    /// `UNKNOWN`
    Unknown,
    /// `DEFERRED`
    Deferred,
    /// `BLOCKED`
    Blocked,
}
impl ProjectExpressionSchemaStatus {
    pub const ALL: &'static [Self] =
        &[Self::Concrete, Self::Unknown, Self::Deferred, Self::Blocked];
    pub fn value(self) -> &'static str {
        match self {
            Self::Concrete => "concrete",
            Self::Unknown => "unknown",
            Self::Deferred => "deferred",
            Self::Blocked => "blocked",
        }
    }
}
impl PartialOrd for ProjectExpressionSchemaStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectExpressionSchemaStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/row_expression_schema.py:114`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectExpressionSchemaReason {
    /// `DIRECT_FIELD`
    DirectField,
    /// `RENAMED_PROJECTION`
    RenamedProjection,
    /// `KNOWN_EXPRESSION_VALUE`
    KnownExpressionValue,
    /// `KNOWN_LET_VALUE`
    KnownLetValue,
    /// `MISSING_VALUE_TYPE`
    MissingValueType,
    /// `UNKNOWN_VALUE_TYPE`
    UnknownValueType,
    /// `UPSTREAM_UNKNOWN`
    UpstreamUnknown,
    /// `UPSTREAM_DEFERRED`
    UpstreamDeferred,
    /// `UPSTREAM_BLOCKED`
    UpstreamBlocked,
    /// `AGGREGATE_OR_GROUPED_DEFERRED`
    AggregateOrGroupedDeferred,
    /// `MISSING_INPUT_FIELD`
    MissingInputField,
    /// `UNAVAILABLE_PROJECT_TYPE`
    UnavailableProjectType,
}
impl ProjectExpressionSchemaReason {
    pub const ALL: &'static [Self] = &[
        Self::DirectField,
        Self::RenamedProjection,
        Self::KnownExpressionValue,
        Self::KnownLetValue,
        Self::MissingValueType,
        Self::UnknownValueType,
        Self::UpstreamUnknown,
        Self::UpstreamDeferred,
        Self::UpstreamBlocked,
        Self::AggregateOrGroupedDeferred,
        Self::MissingInputField,
        Self::UnavailableProjectType,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::DirectField => "direct_field",
            Self::RenamedProjection => "renamed_projection",
            Self::KnownExpressionValue => "known_expression_value",
            Self::KnownLetValue => "known_let_value",
            Self::MissingValueType => "missing_value_type",
            Self::UnknownValueType => "unknown_value_type",
            Self::UpstreamUnknown => "upstream_unknown",
            Self::UpstreamDeferred => "upstream_deferred",
            Self::UpstreamBlocked => "upstream_blocked",
            Self::AggregateOrGroupedDeferred => "aggregate_grouped_deferred",
            Self::MissingInputField => "missing_input_field",
            Self::UnavailableProjectType => "unavailable_project_type",
        }
    }
}
impl PartialOrd for ProjectExpressionSchemaReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectExpressionSchemaReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/row_expression_schema.py:131`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectExpressionSchemaOriginKind {
    /// `SOURCE_FIELD`
    SourceField,
    /// `DIRECT_PROJECTION`
    DirectProjection,
    /// `RENAMED_PROJECTION`
    RenamedProjection,
    /// `DERIVED_EXPRESSION`
    DerivedExpression,
    /// `LET_DERIVED`
    LetDerived,
    /// `AGGREGATE`
    Aggregate,
    /// `UNKNOWN`
    Unknown,
}
impl ProjectExpressionSchemaOriginKind {
    pub const ALL: &'static [Self] = &[
        Self::SourceField,
        Self::DirectProjection,
        Self::RenamedProjection,
        Self::DerivedExpression,
        Self::LetDerived,
        Self::Aggregate,
        Self::Unknown,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::SourceField => "source_field",
            Self::DirectProjection => "direct_projection",
            Self::RenamedProjection => "renamed_projection",
            Self::DerivedExpression => "derived_expression",
            Self::LetDerived => "let_derived",
            Self::Aggregate => "aggregate",
            Self::Unknown => "unknown",
        }
    }
}
impl PartialOrd for ProjectExpressionSchemaOriginKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectExpressionSchemaOriginKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/row_expression_schema.py:144`
/// py: `_project/row_expression_schema.py:143`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectExpressionSchemaResult {
    pub status: ProjectExpressionSchemaStatus,
    pub reason: ProjectExpressionSchemaReason,
    pub output_name: String,
    pub origin: ProjectExpressionSchemaOriginKind,
    pub resolved_type: Option<Arc<ProjectResolvedType>>,
    pub nullability: Option<ProjectRowFieldNullability>,
    pub field_def: Option<Id<FieldDef>>,
    pub location: Option<Arc<SourceLocation>>,
    pub dependency_placeholders: Vec<Expr>,
    pub lineage_placeholders: Vec<Expr>,
}
impl ProjectExpressionSchemaResult {
    /// py: line 158 — the concrete invariants `__post_init__` enforces.
    ///
    /// # Panics
    /// The `ValueError` Python raises for a result that breaks them.
    #[must_use]
    pub fn checked(self) -> Arc<Self> {
        if self.status == ProjectExpressionSchemaStatus::Concrete {
            assert!(
                self.resolved_type.is_some() && self.nullability.is_some(),
                "Concrete expression schema requires type facts"
            );
        } else {
            assert!(
                self.field_def.is_none(),
                "Non-concrete expression schema cannot carry field_def"
            );
        }
        Arc::new(self)
    }
}

/// py: `_project/row_expression_schema.py:179` — adapt supplied row-level
/// type facts into one private project result.
#[must_use]
pub fn adapt_project_row_expression_schema(
    ast: &Ast,
    expression: Expr,
    output_name: &str,
    input_schema: Option<&Arc<ProjectRowSchema>>,
    upstream_state: Option<&Arc<ProjectRelationRowSchemaState>>,
    relation_qualifier: Option<&str>,
    expression_value_types: &IndexMap<Expr, Arc<ValueType>>,
    let_value_types: Option<&IndexMap<String, Arc<ValueType>>>,
    project_type_symbols: Option<&IndexMap<String, Arc<ProjectSymbol>>>,
    fallback_path: Option<&pyvalue::PyStr>,
) -> Arc<ProjectExpressionSchemaResult> {
    let location = _expression_location(ast, expression, fallback_path);
    if let Some(result) = _upstream_non_concrete_result(upstream_state, output_name, &location) {
        return result;
    }
    let effective_input_schema = _effective_input_schema(input_schema, upstream_state);
    // An output of an `enum` has the type of a field that the expression reads.
    let symbols = effective_input_schema.as_ref().map(|schema| {
        let fields: Vec<_> = (schema.fields.values())
            .filter(|field| field.resolved_type.symbol.is_some())
            .cloned()
            .collect();
        crate::_project::project_final_outputs::_project_type_symbols(&fields)
    });
    let project_type_symbols = project_type_symbols.or(symbols.as_ref());
    if let Some(result) = _direct_projection_result(
        ast,
        expression,
        output_name,
        effective_input_schema.as_ref(),
        relation_qualifier,
        &location,
    ) {
        return result;
    }
    if let Some(result) = _let_reference_result(
        ast,
        expression,
        output_name,
        let_value_types,
        project_type_symbols,
        &location,
    ) {
        return result;
    }
    if _contains_semantic_aggregate(ast, expression) {
        return _non_concrete_result(
            ProjectExpressionSchemaStatus::Deferred,
            ProjectExpressionSchemaReason::AggregateOrGroupedDeferred,
            output_name,
            ProjectExpressionSchemaOriginKind::Aggregate,
            &location,
        );
    }
    if _is_direct_projection_shape(ast, expression) {
        return _non_concrete_result(
            ProjectExpressionSchemaStatus::Unknown,
            ProjectExpressionSchemaReason::MissingInputField,
            output_name,
            ProjectExpressionSchemaOriginKind::Unknown,
            &location,
        );
    }
    // shortcut: keyed by node identity; Python's dict compares nodes by value,
    // which also finds an equal copy (an inlined argument); upgrade with the
    // Ast-level structural equality once the semantic lanes add it.
    _value_type_result(
        ast,
        expression_value_types.get(&expression),
        output_name,
        ProjectExpressionSchemaReason::KnownExpressionValue,
        ProjectExpressionSchemaOriginKind::DerivedExpression,
        project_type_symbols,
        &location,
        &[],
        &[],
    )
}

/// py: `_project/row_expression_schema.py:255`
#[must_use]
pub fn _upstream_non_concrete_result(
    upstream_state: Option<&Arc<ProjectRelationRowSchemaState>>,
    output_name: &str,
    location: &Arc<SourceLocation>,
) -> Option<Arc<ProjectExpressionSchemaResult>> {
    let (status, reason) = match upstream_state?.status {
        ProjectRelationRowSchemaStatus::Concrete => return None,
        ProjectRelationRowSchemaStatus::Unknown => (
            ProjectExpressionSchemaStatus::Unknown,
            ProjectExpressionSchemaReason::UpstreamUnknown,
        ),
        ProjectRelationRowSchemaStatus::Deferred => (
            ProjectExpressionSchemaStatus::Deferred,
            ProjectExpressionSchemaReason::UpstreamDeferred,
        ),
        ProjectRelationRowSchemaStatus::Blocked => (
            ProjectExpressionSchemaStatus::Blocked,
            ProjectExpressionSchemaReason::UpstreamBlocked,
        ),
    };
    Some(_non_concrete_result(
        status,
        reason,
        output_name,
        ProjectExpressionSchemaOriginKind::Unknown,
        location,
    ))
}

/// py: `_project/row_expression_schema.py:290`
#[must_use]
pub fn _effective_input_schema(
    input_schema: Option<&Arc<ProjectRowSchema>>,
    upstream_state: Option<&Arc<ProjectRelationRowSchemaState>>,
) -> Option<Arc<ProjectRowSchema>> {
    if let Some(input_schema) = input_schema {
        return Some(input_schema.clone());
    }
    upstream_state
        .filter(|state| state.status == ProjectRelationRowSchemaStatus::Concrete)
        .and_then(|state| state.schema.clone())
}

/// py: `_project/row_expression_schema.py:305`
#[must_use]
pub fn _direct_projection_result(
    ast: &Ast,
    expression: Expr,
    output_name: &str,
    input_schema: Option<&Arc<ProjectRowSchema>>,
    relation_qualifier: Option<&str>,
    location: &Arc<SourceLocation>,
) -> Option<Arc<ProjectExpressionSchemaResult>> {
    let lookup_name = _direct_lookup_name(ast, expression, relation_qualifier)?;
    let input_schema = input_schema.filter(|schema| !schema.is_unknown)?;
    let input_field = input_schema.fields.get(&lookup_name)?;
    let renamed = output_name != input_field.name;
    Some(
        ProjectExpressionSchemaResult {
            status: ProjectExpressionSchemaStatus::Concrete,
            reason: if renamed {
                ProjectExpressionSchemaReason::RenamedProjection
            } else {
                ProjectExpressionSchemaReason::DirectField
            },
            output_name: output_name.to_owned(),
            origin: if renamed {
                ProjectExpressionSchemaOriginKind::RenamedProjection
            } else {
                ProjectExpressionSchemaOriginKind::DirectProjection
            },
            resolved_type: Some(input_field.resolved_type.clone()),
            nullability: Some(input_field.nullability),
            field_def: input_field.field_def,
            location: Some(location.clone()),
            dependency_placeholders: vec![expression],
            lineage_placeholders: vec![expression],
        }
        .checked(),
    )
}

/// py: `_project/row_expression_schema.py:344`
#[must_use]
pub fn _direct_lookup_name(
    ast: &Ast,
    expression: Expr,
    relation_qualifier: Option<&str>,
) -> Option<String> {
    match expression {
        Expr::NameExpr(name) => Some(ast.get(name).name.clone()),
        Expr::DottedNameExpr(dotted) => match &ast.get(dotted).parts[..] {
            [qualifier, name] if Some(qualifier.as_str()) == relation_qualifier => {
                Some(name.clone())
            }
            _ => None,
        },
        _ => None,
    }
}

/// py: `_project/row_expression_schema.py:361`
#[must_use]
pub fn _is_direct_projection_shape(ast: &Ast, expression: Expr) -> bool {
    let _ = ast;
    matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
}

/// py: `_project/row_expression_schema.py:365`
#[must_use]
pub fn _let_reference_result(
    ast: &Ast,
    expression: Expr,
    output_name: &str,
    let_value_types: Option<&IndexMap<String, Arc<ValueType>>>,
    project_type_symbols: Option<&IndexMap<String, Arc<ProjectSymbol>>>,
    location: &Arc<SourceLocation>,
) -> Option<Arc<ProjectExpressionSchemaResult>> {
    let Expr::NameExpr(name) = expression else {
        return None;
    };
    let value_type = let_value_types?.get(&ast.get(name).name)?;
    Some(_value_type_result(
        ast,
        Some(value_type),
        output_name,
        ProjectExpressionSchemaReason::KnownLetValue,
        ProjectExpressionSchemaOriginKind::LetDerived,
        project_type_symbols,
        location,
        &[expression],
        &[expression],
    ))
}

/// py: `_project/row_expression_schema.py:390`
#[must_use]
pub fn _value_type_result(
    ast: &Ast,
    value_type: Option<&Arc<ValueType>>,
    output_name: &str,
    success_reason: ProjectExpressionSchemaReason,
    origin: ProjectExpressionSchemaOriginKind,
    project_type_symbols: Option<&IndexMap<String, Arc<ProjectSymbol>>>,
    location: &Arc<SourceLocation>,
    dependency_placeholders: &[Expr],
    lineage_placeholders: &[Expr],
) -> Arc<ProjectExpressionSchemaResult> {
    let _ = ast;
    let unknown = |reason| {
        _non_concrete_result(
            ProjectExpressionSchemaStatus::Unknown,
            reason,
            output_name,
            ProjectExpressionSchemaOriginKind::Unknown,
            location,
        )
    };
    let Some(value_type) = value_type else {
        return unknown(ProjectExpressionSchemaReason::MissingValueType);
    };
    if value_type.kind == ValueTypeKind::Unknown {
        return unknown(ProjectExpressionSchemaReason::UnknownValueType);
    }
    let converted_nullability = _project_nullability(value_type.nullability);
    let Some(converted_type) = _project_resolved_type(value_type, project_type_symbols) else {
        return unknown(ProjectExpressionSchemaReason::UnavailableProjectType);
    };
    ProjectExpressionSchemaResult {
        status: ProjectExpressionSchemaStatus::Concrete,
        reason: success_reason,
        output_name: output_name.to_owned(),
        origin,
        resolved_type: Some(converted_type),
        nullability: Some(converted_nullability),
        field_def: None,
        location: Some(location.clone()),
        dependency_placeholders: dependency_placeholders.to_vec(),
        lineage_placeholders: lineage_placeholders.to_vec(),
    }
    .checked()
}

/// py: `_project/row_expression_schema.py:446`
#[must_use]
pub fn _project_resolved_type(
    value_type: &Arc<ValueType>,
    project_type_symbols: Option<&IndexMap<String, Arc<ProjectSymbol>>>,
) -> Option<Arc<ProjectResolvedType>> {
    let resolved_type = &value_type.resolved_type;
    if resolved_type.kind == TypeKind::Builtin
        && _PROJECT_BUILTIN_TYPE_NAMES.contains(&resolved_type.name.as_str())
    {
        return Some(Arc::new(ProjectResolvedType {
            name: resolved_type.name.clone(),
            kind: ProjectResolvedTypeKind::Builtin,
            symbol: None,
            nested: None,
            digits: value_type.column_digits(),
        }));
    }
    let symbol = project_type_symbols?.get(&resolved_type.name)?;
    let kind = _project_type_kind(resolved_type.kind, symbol.kind)?;
    Some(Arc::new(ProjectResolvedType {
        name: resolved_type.name.clone(),
        kind,
        symbol: Some(symbol.clone()),
        nested: None,
        digits: value_type.digits,
    }))
}

/// py: `_project/row_expression_schema.py:477`
#[must_use]
pub fn _project_type_kind(
    semantic_kind: TypeKind,
    symbol_kind: ProjectSymbolKind,
) -> Option<ProjectResolvedTypeKind> {
    match (semantic_kind, symbol_kind) {
        (TypeKind::TypeAlias, ProjectSymbolKind::TypeAlias) => {
            Some(ProjectResolvedTypeKind::TypeAlias)
        }
        (TypeKind::Enum, ProjectSymbolKind::Enum) => Some(ProjectResolvedTypeKind::Enum),
        (TypeKind::Shape, ProjectSymbolKind::Shape) => Some(ProjectResolvedTypeKind::Shape),
        _ => None,
    }
}

/// py: `_project/row_expression_schema.py:493`
#[must_use]
pub fn _project_nullability(nullability: EffectiveNullability) -> ProjectRowFieldNullability {
    match nullability {
        EffectiveNullability::NonNull => ProjectRowFieldNullability::NonNull,
        EffectiveNullability::Nullable => ProjectRowFieldNullability::Nullable,
        EffectiveNullability::Unknown => ProjectRowFieldNullability::Unknown,
    }
}

/// py: `_project/row_expression_schema.py:503`
#[must_use]
pub fn _non_concrete_result(
    status: ProjectExpressionSchemaStatus,
    reason: ProjectExpressionSchemaReason,
    output_name: &str,
    origin: ProjectExpressionSchemaOriginKind,
    location: &Arc<SourceLocation>,
) -> Arc<ProjectExpressionSchemaResult> {
    ProjectExpressionSchemaResult {
        status,
        reason,
        output_name: output_name.to_owned(),
        origin,
        resolved_type: None,
        nullability: None,
        field_def: None,
        location: Some(location.clone()),
        dependency_placeholders: Vec::new(),
        lineage_placeholders: Vec::new(),
    }
    .checked()
}

/// `type(expression) not in _KNOWN_EXPRESSIONS` raises `ValueError`.
fn require_known(expression: Expr) {
    // shortcut: Python's ValueError escapes to the caller as an internal
    // error; a panic carries the same text until a caller needs a Result.
    assert!(
        _KNOWN_EXPRESSIONS.contains(&expression.kind()),
        "ValueError: Unsupported expression: {:?}",
        expression.kind()
    );
}

/// py: `_project/row_expression_schema.py:520`
#[must_use]
pub fn _contains_semantic_aggregate(ast: &Ast, expression: Expr) -> bool {
    require_known(expression);
    if let Expr::CallExpr(call) = expression
        && let NameOrDotted::NameExpr(callee) = ast.get(call).callee
        && _SEMANTIC_AGGREGATE_NAMES.contains(&ast.get(callee).name.as_str())
        && list_generator_of(ast, expression).is_none()
    {
        return true;
    }
    _child_expressions(ast, expression)
        .into_iter()
        .any(|child| _contains_semantic_aggregate(ast, child))
}

/// py: `_project/row_expression_schema.py:535`
#[must_use]
pub fn _child_expressions(ast: &Ast, expression: Expr) -> Vec<Expr> {
    require_known(expression);
    match expression {
        Expr::CallExpr(id) => {
            let call = ast.get(id);
            let callee = match call.callee {
                NameOrDotted::NameExpr(name) => Expr::NameExpr(name),
                NameOrDotted::DottedNameExpr(dotted) => Expr::DottedNameExpr(dotted),
            };
            std::iter::once(callee)
                .chain(call.arguments.iter().copied())
                .collect()
        }
        Expr::UnaryExpr(id) => vec![ast.get(id).operand],
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            vec![node.when_true, node.condition, node.when_false]
        }
        Expr::MembershipExpr(id) => {
            let node = ast.get(id);
            std::iter::once(node.value)
                .chain(node.options.iter().copied())
                .collect()
        }
        Expr::RelationMembershipExpr(id) => vec![ast.get(id).value],
        Expr::CastExpr(id) => vec![ast.get(id).value],
        Expr::BinaryExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            vec![node.value, node.lower, node.upper]
        }
        Expr::IsNullExpr(id) => vec![ast.get(id).value],
        Expr::GeneratorExpr(_) => child_expressions(ast, expression),
        _ => Vec::new(),
    }
}

/// py: `_project/row_expression_schema.py:563`
#[must_use]
pub fn _expression_location(
    ast: &Ast,
    expression: Expr,
    fallback_path: Option<&pyvalue::PyStr>,
) -> Arc<SourceLocation> {
    let span = expression_span(ast, expression);
    Arc::new(SourceLocation::new(
        span.path
            .as_deref()
            .filter(|path| !path.is_empty())
            .or(fallback_path)
            .cloned(),
        i64::from(span.line),
        i64::from(span.column),
        Some(i64::from(span.end_line)),
        Some(i64::from(span.end_column)),
    ))
}
