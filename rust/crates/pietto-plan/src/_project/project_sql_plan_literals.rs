//! Mirror of `pietto._project.project_sql_plan_literals` (`src/pietto/_project/project_sql_plan_literals.py`, 663 lines; Pietto 191f0eed).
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

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, Id, LiteralExpr, LiteralValue, NodeId, NodeKind,
};
use pietto_semantic::py::LiteralExprOrParameterRefExpr;
use pietto_semantic::semantic::model::{TypeKind, ValueType, ValueTypeKind};

use crate::_project::project_sql_plan::{
    ProjectSQLOriginProvenance, ProjectSQLPlan, ProjectSQLPlanRef, ProjectSQLPlanRefKind, Raised,
};
use crate::_project::project_sql_plan_expressions::{
    ProjectSQLExpression, ProjectSQLExpressionDemand, ProjectSQLScalarEvidence, ProjectSQLSite,
};

/// py: `_project/project_sql_plan_literals.py:41`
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
    NodeKind::ParameterRefExpr,
    NodeKind::GeneratorExpr,
];

/// `ProjectSQLLiteralPosition.context`: the plan consumer a literal is read from.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLLiteralContext {
    ProjectSQLSourceBinding(Arc<crate::_project::project_sql_plan::ProjectSQLSourceBinding>),
    ProjectSQLPort(Arc<crate::_project::project_sql_plan::ProjectSQLPort>),
    ProjectSQLSite(ProjectSQLSite),
    ProjectSQLWindowArgument(
        Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowArgument>,
    ),
    ProjectSQLWindowPolicy(Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowPolicy>),
    ProjectSQLOrderItem(Arc<crate::_project::project_sql_plan_results::ProjectSQLOrderItem>),
    ProjectSQLResultLimit(Arc<crate::_project::project_sql_plan_results::ProjectSQLResultLimit>),
}

impl ProjectSQLLiteralContext {
    /// `context.ref`.
    pub fn r#ref(&self) -> &Arc<ProjectSQLPlanRef> {
        match self {
            Self::ProjectSQLSourceBinding(v) => &v.r#ref,
            Self::ProjectSQLPort(v) => &v.r#ref,
            Self::ProjectSQLSite(v) => v.r#ref(),
            Self::ProjectSQLWindowArgument(v) => &v.r#ref,
            Self::ProjectSQLWindowPolicy(v) => &v.r#ref,
            Self::ProjectSQLOrderItem(v) => &v.r#ref,
            Self::ProjectSQLResultLimit(v) => &v.r#ref,
        }
    }
}

/// `ProjectSQLLiteralPosition.evidence`: the retained authority of the consumer.
#[derive(Clone)]
pub enum ProjectSQLLiteralEvidence {
    /// A source binding's `source`.
    ProjectIRReusedEffectiveOutput(
        Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRReusedEffectiveOutput>,
    ),
    /// A type argument's `port.field` when no type resolution is retained.
    ProjectIROutputFieldOccurrence(
        Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>,
    ),
    /// A type argument's retained resolution.
    ProjectResolvedModuleTypeReference(
        Arc<pietto_project_core::_project::module_resolution::ProjectResolvedModuleTypeReference>,
    ),
    /// A site's `evidence`, or one of its aggregate composition facts.
    ProjectSQLScalarEvidence(ProjectSQLScalarEvidence),
    ProjectSQLWindowArgument(Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowArgument>),
    ProjectSQLWindowPolicy(Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowPolicy>),
    /// An order item's `source`.
    ProjectRelationOrderItem(
        Arc<pietto_project_core::_project::project_final_outputs::ProjectRelationOrderItem>,
    ),
    /// A result limit's `source`.
    ProjectRelationLimitOrProjectIRProvidedCardinalityUpperBound(
        crate::py::ProjectRelationLimitOrProjectIRProvidedCardinalityUpperBound,
    ),
}

impl PartialEq for ProjectSQLLiteralEvidence {
    /// Python's `is` for the object members; the two unions compare as they derive.
    fn eq(&self, other: &Self) -> bool {
        use ProjectSQLLiteralEvidence as V;
        match (self, other) {
            (V::ProjectIRReusedEffectiveOutput(a), V::ProjectIRReusedEffectiveOutput(b)) => {
                Arc::ptr_eq(a, b)
            }
            (V::ProjectIROutputFieldOccurrence(a), V::ProjectIROutputFieldOccurrence(b)) => {
                Arc::ptr_eq(a, b)
            }
            (
                V::ProjectResolvedModuleTypeReference(a),
                V::ProjectResolvedModuleTypeReference(b),
            ) => Arc::ptr_eq(a, b),
            (V::ProjectSQLScalarEvidence(a), V::ProjectSQLScalarEvidence(b)) => a == b,
            (V::ProjectSQLWindowArgument(a), V::ProjectSQLWindowArgument(b)) => Arc::ptr_eq(a, b),
            (V::ProjectSQLWindowPolicy(a), V::ProjectSQLWindowPolicy(b)) => Arc::ptr_eq(a, b),
            (V::ProjectRelationOrderItem(a), V::ProjectRelationOrderItem(b)) => Arc::ptr_eq(a, b),
            (
                V::ProjectRelationLimitOrProjectIRProvidedCardinalityUpperBound(a),
                V::ProjectRelationLimitOrProjectIRProvidedCardinalityUpperBound(b),
            ) => a == b,
            _ => false,
        }
    }
}

/// py: `_project/project_sql_plan_literals.py:67`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLLiteralPolicy {
    /// `PRESERVE_LITERALS`
    PreserveLiterals,
    /// `BIND_SAFE_LITERALS`
    BindSafeLiterals,
}
impl ProjectSQLLiteralPolicy {
    pub const ALL: &'static [Self] = &[Self::PreserveLiterals, Self::BindSafeLiterals];
    pub fn value(self) -> &'static str {
        match self {
            Self::PreserveLiterals => "preserve_literals",
            Self::BindSafeLiterals => "bind_safe_literals",
        }
    }
}
impl PartialOrd for ProjectSQLLiteralPolicy {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLLiteralPolicy {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_literals.py:72`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLLiteralRole {
    /// `SELECT`
    Select,
    /// `LET`
    Let,
    /// `WHERE`
    Where,
    /// `ON`
    On,
    /// `AGGREGATE_ARGUMENT`
    AggregateArgument,
    /// `SATISFYING`
    Satisfying,
    /// `QUALIFY`
    Qualify,
    /// `WINDOW_ARGUMENT`
    WindowArgument,
    /// `WINDOW_PARTITION`
    WindowPartition,
    /// `WINDOW_ORDER`
    WindowOrder,
    /// `FRAME`
    Frame,
    /// `ORDER`
    Order,
    /// `LIMIT`
    Limit,
    /// `CONNECTOR`
    Connector,
    /// `TYPE`
    Type,
    /// `UNKNOWN`
    Unknown,
}
impl ProjectSQLLiteralRole {
    pub const ALL: &'static [Self] = &[
        Self::Select,
        Self::Let,
        Self::Where,
        Self::On,
        Self::AggregateArgument,
        Self::Satisfying,
        Self::Qualify,
        Self::WindowArgument,
        Self::WindowPartition,
        Self::WindowOrder,
        Self::Frame,
        Self::Order,
        Self::Limit,
        Self::Connector,
        Self::Type,
        Self::Unknown,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Let => "let",
            Self::Where => "where",
            Self::On => "on",
            Self::AggregateArgument => "aggregate_argument",
            Self::Satisfying => "satisfying",
            Self::Qualify => "qualify",
            Self::WindowArgument => "window_argument",
            Self::WindowPartition => "window_partition",
            Self::WindowOrder => "window_order",
            Self::Frame => "frame",
            Self::Order => "relation_order",
            Self::Limit => "limit",
            Self::Connector => "connector",
            Self::Type => "type_argument",
            Self::Unknown => "unknown",
        }
    }
}
impl PartialOrd for ProjectSQLLiteralRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLLiteralRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_literals.py:91`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLLiteralDisposition {
    /// `BOUND`
    Bound,
    /// `PRESERVED_WITH_REASON`
    PreservedWithReason,
}
impl ProjectSQLLiteralDisposition {
    pub const ALL: &'static [Self] = &[Self::Bound, Self::PreservedWithReason];
    pub fn value(self) -> &'static str {
        match self {
            Self::Bound => "bound",
            Self::PreservedWithReason => "preserved_with_reason",
        }
    }
}
impl PartialOrd for ProjectSQLLiteralDisposition {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLLiteralDisposition {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_literals.py:96`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLLiteralReason {
    /// `POLICY`
    Policy,
    /// `SPECIALIZED`
    Specialized,
    /// `CALL_ARGUMENT`
    CallArgument,
    /// `UNKNOWN_CONTEXT`
    UnknownContext,
    /// `NULL`
    Null,
    /// `TYPED_NULL`
    TypedNull,
    /// `TYPE_UNAVAILABLE`
    TypeUnavailable,
    /// `NON_BUILTIN`
    NonBuiltin,
    /// `VALUE_REPRESENTATION`
    ValueRepresentation,
    /// `NONFINITE`
    Nonfinite,
}
impl ProjectSQLLiteralReason {
    pub const ALL: &'static [Self] = &[
        Self::Policy,
        Self::Specialized,
        Self::CallArgument,
        Self::UnknownContext,
        Self::Null,
        Self::TypedNull,
        Self::TypeUnavailable,
        Self::NonBuiltin,
        Self::ValueRepresentation,
        Self::Nonfinite,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Policy => "preserve_policy",
            Self::Specialized => "specialized_or_structural_context",
            Self::CallArgument => "call_argument_subtree",
            Self::UnknownContext => "unknown_extraction_context",
            Self::Null => "untyped_null",
            Self::TypedNull => "contextual_typed_null",
            Self::TypeUnavailable => "literal_type_unavailable",
            Self::NonBuiltin => "not_an_admitted_builtin",
            Self::ValueRepresentation => "original_scalar_representation_unavailable",
            Self::Nonfinite => "nonfinite_float",
        }
    }
}
impl PartialOrd for ProjectSQLLiteralReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLLiteralReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_literals.py:109`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLLiteralTag {
    /// `BOOL`
    Bool,
    /// `INT`
    Int,
    /// `TEXT`
    Text,
    /// `FLOAT`
    Float,
}
impl ProjectSQLLiteralTag {
    pub const ALL: &'static [Self] = &[Self::Bool, Self::Int, Self::Text, Self::Float];
    pub fn value(self) -> &'static str {
        match self {
            Self::Bool => "Bool",
            Self::Int => "Int",
            Self::Text => "Text",
            Self::Float => "Float",
        }
    }
}
impl PartialOrd for ProjectSQLLiteralTag {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLLiteralTag {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_literals.py:117`
pub struct ProjectSQLLiteralPosition {
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub owner:
        std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub context: ProjectSQLLiteralContext,
    pub context_ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub role: crate::_project::project_sql_plan_literals::ProjectSQLLiteralRole,
    pub literal: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LiteralExpr>,
    pub ancestry: Vec<(pietto_ast::ast_nodes::Expr, i64)>,
    pub value_type: Option<std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub evidence: ProjectSQLLiteralEvidence,
    pub expression: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLLiteralPosition {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLLiteralPosition {}
impl std::hash::Hash for ProjectSQLLiteralPosition {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_literals.py:134`
pub struct ProjectSQLLiteralSite {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position:
        std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLLiteralPosition>,
    pub span: pietto_ast::ast_nodes::Span,
    pub disposition: crate::_project::project_sql_plan_literals::ProjectSQLLiteralDisposition,
    pub reason: Option<crate::_project::project_sql_plan_literals::ProjectSQLLiteralReason>,
}
impl PartialEq for ProjectSQLLiteralSite {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLLiteralSite {}
impl std::hash::Hash for ProjectSQLLiteralSite {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_literals.py:143`
pub struct ProjectSQLLiteralSlot {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLLiteralSite>,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub tag: crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag,
}
impl PartialEq for ProjectSQLLiteralSlot {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLLiteralSlot {}
impl std::hash::Hash for ProjectSQLLiteralSlot {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_literals.py:151`
pub struct ProjectSQLFixedLiteralValue {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub slot: std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLLiteralSlot>,
    pub tag: crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag,
    /// `bool | int | str | float`, or a `float`'s written digits (never `None` or a date).
    pub value: LiteralValue,
}
impl PartialEq for ProjectSQLFixedLiteralValue {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLFixedLiteralValue {}
impl std::hash::Hash for ProjectSQLFixedLiteralValue {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_literals.py:159`
pub struct ProjectSQLBindUse {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub slot: std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLLiteralSlot>,
    pub expression: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLBindUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLBindUse {}
impl std::hash::Hash for ProjectSQLBindUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_literals.py:166`
pub struct ProjectSQLFixedEnvelope {
    pub scope: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanScope>,
    pub policy: crate::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy,
    pub slots:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLLiteralSlot>>,
    pub values: Vec<
        std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLFixedLiteralValue>,
    >,
}
impl PartialEq for ProjectSQLFixedEnvelope {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLFixedEnvelope {}
impl std::hash::Hash for ProjectSQLFixedEnvelope {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_literals.py:173`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLLiteralRequirement {
    /// `DATA_TYPE`
    DataType,
    /// `NULLABILITY`
    Nullability,
    /// `RANGE_PRECISION`
    RangePrecision,
    /// `OPERATOR_OPERAND`
    OperatorOperand,
    /// `COLLATION_OVERLOAD`
    CollationOverload,
}
impl ProjectSQLLiteralRequirement {
    pub const ALL: &'static [Self] = &[
        Self::DataType,
        Self::Nullability,
        Self::RangePrecision,
        Self::OperatorOperand,
        Self::CollationOverload,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::DataType => "exact_data_representation",
            Self::Nullability => "original_nullability",
            Self::RangePrecision => "exact_range_and_precision",
            Self::OperatorOperand => "typed_operator_and_operand_context",
            Self::CollationOverload => "applicable_collation_and_overload",
        }
    }
}
impl PartialOrd for ProjectSQLLiteralRequirement {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLLiteralRequirement {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_literals.py:182`
pub struct ProjectSQLLiteralDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub r#use: std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLBindUse>,
    pub value:
        std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLFixedLiteralValue>,
    pub contexts: Vec<
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLExpressionDemand>,
    >,
    pub requirements: Vec<crate::_project::project_sql_plan_literals::ProjectSQLLiteralRequirement>,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLLiteralDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLLiteralDemand {}
impl std::hash::Hash for ProjectSQLLiteralDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_literals.py:193`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Witness {
    ProjectSQLLiteralSite(
        std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLLiteralSite>,
    ),
    ProjectSQLLiteralSlot(
        std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLLiteralSlot>,
    ),
    ProjectSQLFixedLiteralValue(
        std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLFixedLiteralValue>,
    ),
    ProjectSQLBindUse(
        std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLBindUse>,
    ),
}

/// One literal and its ancestry: each edge is the exact parent and the ordered operand index, root first.
pub type LiteralNode = (Id<LiteralExpr>, Vec<(Expr, i64)>);

/// py: `_project/project_sql_plan_literals.py:201`
///
/// Closed, iterative source traversal; windows own their separate consumers.
pub fn literal_nodes(
    ast: &Ast,
    expression: Expr,
    leaves: &[Expr],
) -> Result<Vec<LiteralNode>, Raised> {
    let mut pending: Vec<(Expr, Option<usize>)> = vec![(expression, None)];
    let mut links: Vec<(Expr, i64, Option<usize>)> = Vec::new();
    let terminals: HashSet<NodeId> = leaves.iter().map(|leaf| leaf.raw()).collect();
    let mut found = Vec::new();
    while let Some((node, predecessor)) = pending.pop() {
        if terminals.contains(&node.raw()) {
            continue;
        }
        if !_KNOWN_EXPRESSIONS.contains(&node.kind()) {
            return Err(Raised::value_error(&format!(
                "Unsupported literal expression: {}",
                node.kind().name()
            )));
        }
        if let Expr::LiteralExpr(literal) = node {
            let mut ancestry = Vec::new();
            let mut current = predecessor;
            while let Some(index) = current {
                let (parent, position, next) = links[index];
                ancestry.push((parent, position));
                current = next;
            }
            ancestry.reverse();
            found.push((literal, ancestry));
        }
        let children: Vec<Expr> = match node {
            Expr::AnyExpr(id) => vec![ast.get(id).predicate],
            Expr::BinaryExpr(id) => vec![ast.get(id).left, ast.get(id).right],
            Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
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
            Expr::RelationMembershipExpr(id) => vec![ast.get(id).value],
            Expr::CastExpr(id) => vec![ast.get(id).value],
            Expr::CallExpr(id) => ast.get(id).arguments.clone(),
            // A list operation's body and test (S06); its collected field is no literal.
            Expr::GeneratorExpr(id) if ast.get(id).source_read.is_some() => {
                let n = ast.get(id);
                std::iter::once(n.body).chain(n.condition).collect()
            }
            _ => Vec::new(),
        };
        for (i, child) in children.into_iter().enumerate().rev() {
            links.push((node, i as i64, predecessor));
            pending.push((child, Some(links.len() - 1)));
        }
    }
    Ok(found)
}

/// One `(port, type argument value, resolution)` of [`type_arguments`].
pub type TypeArgument = (
    Arc<crate::_project::project_sql_plan::ProjectSQLPort>,
    Expr,
    Option<
        Arc<pietto_project_core::_project::module_resolution::ProjectResolvedModuleTypeReference>,
    >,
);

/// py: `_project/project_sql_plan_literals.py:248`
///
/// Only types consumed by reached source fields; follow retained alias links.
pub fn type_arguments(ast: &Ast, plan: &ProjectSQLPlan) -> Result<Vec<TypeArgument>, Raised> {
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as D;
    let root = plan.scope.analysis_bundle.root();
    let types = &root
        .base_plan
        .attribution
        ._authority
        .type_source_resolutions;
    let mut found = Vec::new();
    for port in &plan.source_ports {
        let Some(field) = port.field.evidence.field_def else {
            continue;
        };
        let mut expression = Some(ast.get(field).type_expr);
        let mut seen = HashSet::new();
        while let Some(current) = expression {
            if !seen.insert(current) {
                return Err(Raised::value_error(
                    "Type source contains a repeated alias context.",
                ));
            }
            let node = ast.get(current);
            let no_path = pyvalue::PyStr::new();
            let path = node.span.path.as_deref().unwrap_or(&no_path);
            let matches: Vec<_> = types
                ._environments_by_path
                .get(path)
                .map(|environment| {
                    environment
                        .find_type_expr(ast, current)
                        .into_iter()
                        .filter(|item| item.reference.type_expr == current)
                        .collect()
                })
                .unwrap_or_default();
            let resolution = if matches.len() == 1 {
                Some(matches[0].clone())
            } else {
                None
            };
            for argument in &node.arguments {
                found.push((port.clone(), ast.get(*argument).value, resolution.clone()));
            }
            // Read an already selected edge; no resolve/infer/compose call.
            let Some(symbol) = resolution.as_ref().and_then(|r| r.direct_symbol.as_ref()) else {
                break;
            };
            expression = match &symbol.target_occurrence.definition {
                D::Definition(Definition::TypeDef(definition)) => Some(ast.get(*definition).base),
                _ => None,
            };
        }
    }
    Ok(found)
}

/// One consumer root of [`positions`].
struct Root {
    context: ProjectSQLLiteralContext,
    expression: Option<Expr>,
    role: ProjectSQLLiteralRole,
    evidence: ProjectSQLLiteralEvidence,
    types: IndexMap<Expr, Arc<ValueType>>,
    consumer: Option<Arc<ProjectSQLPlanRef>>,
    owner: Option<Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>>,
    leaves: Vec<Expr>,
}

fn key_error() -> Raised {
    // shortcut: Python's KeyError message is the repr of a plan object; nothing reads it.
    Raised::new("KeyError", "missing plan reference")
}

/// py: `_project/project_sql_plan_literals.py:287`
///
/// Read only evaluated/source-component consumers, never proof/type payloads.
/// Definition order is dependency-first. Within one definition: scalar sites in
/// stage order, window arguments/components, ORDER, LIMIT.
pub fn positions(
    ast: &Ast,
    plan: &ProjectSQLPlan,
) -> Result<Vec<Arc<ProjectSQLLiteralPosition>>, Raised> {
    use crate::_project::project_sql_plan_aggregation as aggregation;
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpressionRole as E;
    use ProjectSQLLiteralRole as R;
    let role_map = |role: E| match role {
        E::Select => R::Select,
        E::Let => R::Let,
        E::Where => R::Where,
        E::Match => R::On,
        E::AggregateArgument => R::AggregateArgument,
        E::Satisfying => R::Satisfying,
        E::Qualify => R::Qualify,
        #[allow(unreachable_patterns)]
        _ => R::Unknown,
    };
    let definitions: IndexMap<Arc<ProjectSQLPlanRef>, _> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (d.r#ref.clone(), d.clone()))
        .collect();
    let owners: IndexMap<
        *const pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
        _,
    > = plan
        .bindings
        .definitions
        .iter()
        .map(|d| {
            (
                Arc::as_ptr(&crate::_project::project_sql_plan::entry_owner(&d.entry)),
                d.r#ref.clone(),
            )
        })
        .collect();
    let mut roots: IndexMap<Arc<ProjectSQLPlanRef>, Vec<Root>> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (d.r#ref.clone(), Vec::new()))
        .collect();
    let expressions: IndexMap<(Arc<ProjectSQLPlanRef>, NodeId), &ProjectSQLExpression> = plan
        .expressions
        .iter()
        .map(|e| ((e.site().r#ref().clone(), e.node()), e))
        .collect();
    let mut add = |definition: &Arc<ProjectSQLPlanRef>, root: Root| -> Result<(), Raised> {
        roots.get_mut(definition).ok_or_else(key_error)?.push(root);
        Ok(())
    };
    let plain = |context, expression, role, evidence| Root {
        context,
        expression: Some(expression),
        role,
        evidence,
        types: IndexMap::new(),
        consumer: None,
        owner: None,
        leaves: Vec::new(),
    };

    for source in &plan.sources {
        add(
            &source.r#ref,
            plain(
                ProjectSQLLiteralContext::ProjectSQLSourceBinding(source.clone()),
                Expr::CallExpr(source.connector),
                R::Connector,
                ProjectSQLLiteralEvidence::ProjectIRReusedEffectiveOutput(source.source.clone()),
            ),
        )?;
    }
    for (port, expression, resolution) in type_arguments(ast, plan)? {
        let mut root = plain(
            ProjectSQLLiteralContext::ProjectSQLPort(port.clone()),
            expression,
            R::Type,
            match &resolution {
                None => {
                    ProjectSQLLiteralEvidence::ProjectIROutputFieldOccurrence(port.field.clone())
                }
                Some(r) => ProjectSQLLiteralEvidence::ProjectResolvedModuleTypeReference(r.clone()),
            },
        );
        root.owner = resolution.map(|r| r.reference.owner.clone());
        add(&port.owner, root)?;
    }
    for site in &plan.expression_sites {
        let evidence = site.evidence();
        let root = match site {
            ProjectSQLSite::ProjectSQLAggregateSite(site) => Some(site.expression),
            ProjectSQLSite::ProjectSQLMatchSite(site) => site.evidence.expression,
            ProjectSQLSite::ProjectSQLExpressionSite(s) => Some(
                crate::_project::project_sql_plan::_normalized_scalar_expression(
                    ast,
                    occurrence_expression(ast, &s.occurrence),
                    &evidence,
                )?,
            ),
            ProjectSQLSite::ProjectSQLJoinedSite(s) => Some(
                crate::_project::project_sql_plan::_normalized_scalar_expression(
                    ast,
                    occurrence_expression(ast, &s.occurrence),
                    &evidence,
                )?,
            ),
            ProjectSQLSite::ProjectSQLQualifySite(s) => Some(
                crate::_project::project_sql_plan::_normalized_scalar_expression(
                    ast,
                    ast.get(s.occurrence).expression,
                    &evidence,
                )?,
            ),
        };
        let definition = owners
            .get(&Arc::as_ptr(site.owner()))
            .ok_or_else(key_error)?
            .clone();
        let aggregate = match site {
            ProjectSQLSite::ProjectSQLAggregateSite(site) => Some(site),
            _ => None,
        };
        let types = match aggregate {
            Some(site) => aggregation::site_types(ast, site),
            None => crate::_project::project_sql_plan::expression_types(ast, &evidence)?,
        };
        let leaves = match aggregate.map(|site| &site.evidence) {
            Some(aggregation::Evidence::ProjectAggregateCompositionResultFact(fact)) => {
                aggregation::composition_references(ast, fact)
            }
            _ => Vec::new(),
        };
        let role = role_map(site.role());
        add(
            &definition,
            Root {
                context: ProjectSQLLiteralContext::ProjectSQLSite(site.clone()),
                expression: root,
                role,
                evidence: ProjectSQLLiteralEvidence::ProjectSQLScalarEvidence(evidence),
                types,
                consumer: Some(site.r#ref().clone()),
                owner: None,
                leaves,
            },
        )?;
        if let Some(aggregate) = aggregate
            && !aggregation::site_expansions(ast, aggregate)?.is_empty()
        {
            let mut seen = HashSet::new();
            for fact in aggregation::site_compositions(aggregate) {
                if !seen.insert(Arc::as_ptr(&fact)) {
                    continue;
                }
                add(
                    &definition,
                    Root {
                        context: ProjectSQLLiteralContext::ProjectSQLSite(site.clone()),
                        expression: Some(fact.expression),
                        role,
                        evidence: ProjectSQLLiteralEvidence::ProjectSQLScalarEvidence(
                            ProjectSQLScalarEvidence::Evidence(
                                aggregation::Evidence::ProjectAggregateCompositionResultFact(
                                    fact.clone(),
                                ),
                            ),
                        ),
                        types: fact.expression_value_types.clone(),
                        consumer: Some(site.r#ref().clone()),
                        owner: None,
                        leaves: aggregation::composition_references(ast, &fact),
                    },
                )?;
            }
        }
    }
    let windows: IndexMap<Arc<ProjectSQLPlanRef>, _> = plan
        .windows
        .iter()
        .map(|w| (w.r#ref.clone(), w.clone()))
        .collect();
    for argument in &plan.window_arguments {
        let window = windows.get(&argument.window).ok_or_else(key_error)?;
        let mut root = plain(
            ProjectSQLLiteralContext::ProjectSQLWindowArgument(argument.clone()),
            argument.expression,
            R::WindowArgument,
            ProjectSQLLiteralEvidence::ProjectSQLWindowArgument(argument.clone()),
        );
        root.types.extend(
            argument
                .value_type
                .clone()
                .map(|t| (argument.expression, t)),
        );
        add(&window.definition, root)?;
    }
    for policy in &plan.window_policies {
        let window = windows.get(&policy.window).ok_or_else(key_error)?;
        let spec = ast.get(ast.get(window.effective).spec);
        let context = ProjectSQLLiteralContext::ProjectSQLWindowPolicy(policy.clone());
        let evidence = ProjectSQLLiteralEvidence::ProjectSQLWindowPolicy(policy.clone());
        for expression in &spec.partition_by {
            add(
                &window.definition,
                plain(
                    context.clone(),
                    *expression,
                    R::WindowPartition,
                    evidence.clone(),
                ),
            )?;
        }
        for item in &spec.order_by {
            add(
                &window.definition,
                plain(
                    context.clone(),
                    ast.get(*item).expression,
                    R::WindowOrder,
                    evidence.clone(),
                ),
            )?;
        }
        let frame = ast.get(spec.frame);
        for bound in [frame.start, frame.end].into_iter().flatten() {
            if let Some(offset) = ast.get(bound).offset {
                add(
                    &window.definition,
                    plain(context.clone(), offset, R::Frame, evidence.clone()),
                )?;
            }
        }
    }
    let orders: IndexMap<Arc<ProjectSQLPlanRef>, _> = plan
        .orders
        .iter()
        .map(|o| (o.r#ref.clone(), o.clone()))
        .collect();
    let boundaries: IndexMap<Arc<ProjectSQLPlanRef>, _> = plan
        .result_boundaries
        .iter()
        .map(|b| (b.r#ref.clone(), b.clone()))
        .collect();
    for item in &plan.order_items {
        let order = orders.get(&item.ordering).ok_or_else(key_error)?;
        let definition = boundaries
            .get(&order.boundary)
            .ok_or_else(key_error)?
            .definition
            .clone();
        let mut root = plain(
            ProjectSQLLiteralContext::ProjectSQLOrderItem(item.clone()),
            ast.get(item.source.item).expression,
            R::Order,
            ProjectSQLLiteralEvidence::ProjectRelationOrderItem(item.source.clone()),
        );
        root.types = crate::_project::project_sql_plan_results::order_types(&item.source);
        add(&definition, root)?;
    }
    for limit in &plan.result_limits {
        let LiteralExprOrParameterRefExpr::LiteralExpr(literal) = limit.operand else {
            continue;
        };
        let definition = boundaries
            .get(&limit.boundary)
            .ok_or_else(key_error)?
            .definition
            .clone();
        add(
            &definition,
            plain(
                ProjectSQLLiteralContext::ProjectSQLResultLimit(limit.clone()),
                Expr::LiteralExpr(literal),
                R::Limit,
                ProjectSQLLiteralEvidence::ProjectRelationLimitOrProjectIRProvidedCardinalityUpperBound(
                    limit.source.clone(),
                ),
            ),
        )?;
    }
    let mut found = Vec::new();
    for (definition, entries) in &roots {
        for root in entries {
            let Some(expression) = root.expression else {
                return Err(Raised::value_error(
                    "Unsupported literal expression: NoneType",
                ));
            };
            for (literal, ancestry) in literal_nodes(ast, expression, &root.leaves)? {
                let owner = match &root.owner {
                    Some(owner) => owner.clone(),
                    None => crate::_project::project_sql_plan::entry_owner(
                        &definitions.get(definition).ok_or_else(key_error)?.entry,
                    ),
                };
                let expression = root
                    .consumer
                    .as_ref()
                    .and_then(|consumer| expressions.get(&(consumer.clone(), literal.raw())))
                    .map(|e| e.r#ref().clone());
                found.push(Arc::new(ProjectSQLLiteralPosition {
                    definition: definition.clone(),
                    owner,
                    context: root.context.clone(),
                    context_ref: root.context.r#ref().clone(),
                    role: root.role,
                    literal,
                    ancestry,
                    value_type: root.types.get(&Expr::LiteralExpr(literal)).cloned(),
                    evidence: root.evidence.clone(),
                    expression,
                }));
            }
        }
    }
    Ok(found)
}

/// `site.occurrence.expression` of a LET binding, WHERE clause or SELECT item.
fn occurrence_expression(
    ast: &Ast,
    occurrence: &crate::py::LetBindingOrWhereClauseOrSelectItem,
) -> Expr {
    use crate::py::LetBindingOrWhereClauseOrSelectItem as O;
    match occurrence {
        O::LetBinding(id) => ast.get(*id).expression,
        O::WhereClause(id) => ast.get(*id).expression,
        O::SelectItem(id) => ast.get(*id).expression,
    }
}

/// Whether `value_type` is a known, admitted builtin type (`definition is None`).
fn known_builtin(
    value_type: Option<&Arc<ValueType>>,
) -> Option<&Arc<pietto_semantic::semantic::model::ResolvedType>> {
    let value_type = value_type?;
    (value_type.kind == ValueTypeKind::Known
        && value_type.resolved_type.kind == TypeKind::Builtin
        && value_type.resolved_type.definition.is_none())
    .then_some(&value_type.resolved_type)
}

/// py: `_project/project_sql_plan_literals.py:469`
///
/// Builder-only positive eligibility; verification implements its own rule.
pub fn classify(
    ast: &Ast,
    position: &ProjectSQLLiteralPosition,
    policy: ProjectSQLLiteralPolicy,
) -> Result<Option<ProjectSQLLiteralReason>, Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan_requirements::calls::hit("literals.classify");
    use ProjectSQLLiteralReason as Why;
    use ProjectSQLLiteralRole as R;
    if position
        .ancestry
        .iter()
        .any(|(parent, _)| !_KNOWN_EXPRESSIONS.contains(&parent.kind()))
    {
        return Err(Raised::value_error(
            "Unsupported literal expression context",
        ));
    }
    if position.role == R::WindowArgument {
        return Ok(Some(Why::Specialized));
    }
    let value = &ast.get(position.literal).value;
    if matches!(value, LiteralValue::None) {
        return Ok(Some(
            if known_builtin(position.value_type.as_ref()).is_some() {
                Why::TypedNull
            } else {
                Why::Null
            },
        ));
    }
    if policy == ProjectSQLLiteralPolicy::PreserveLiterals {
        return Ok(Some(Why::Policy));
    }
    // A signed minimum has no positive Int operand to substitute for
    // the digit token. An existing slot rebound to the same number has
    // an ordinary source literal and must keep its position.
    if (matches!(value, LiteralValue::Int(n) if n.digit_count() == 19 && *n == i64::MIN.into())
        && ast.replaced_literal(position.literal.raw()).is_none())
        || !matches!(
            position.role,
            R::Select | R::Let | R::Where | R::On | R::Unknown
        )
    {
        return Ok(Some(Why::Specialized));
    }
    if position.role == R::Unknown || position.expression.is_none() {
        return Ok(Some(Why::UnknownContext));
    }
    if position
        .ancestry
        .iter()
        .any(|(parent, _)| matches!(parent, Expr::CallExpr(_)))
    {
        return Ok(Some(Why::CallArgument));
    }
    if position.ancestry.iter().any(|(parent, _)| {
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
        return Ok(Some(Why::UnknownContext));
    }
    // The value is not None here, so Python's `NULL if value is None` arms reduce to their other branch.
    let Some(value_type) = position
        .value_type
        .as_ref()
        .filter(|t| t.kind == ValueTypeKind::Known)
    else {
        return Ok(Some(Why::TypeUnavailable));
    };
    let resolved = &value_type.resolved_type;
    if resolved.kind != TypeKind::Builtin || resolved.definition.is_some() {
        return Ok(Some(Why::NonBuiltin));
    }
    let Some(tag) = ProjectSQLLiteralTag::ALL
        .iter()
        .copied()
        .find(|tag| tag.value() == resolved.name)
    else {
        return Ok(Some(Why::NonBuiltin));
    };
    if tag == ProjectSQLLiteralTag::Float && value.binary64().is_some_and(|x| !x.is_finite()) {
        return Ok(Some(Why::Nonfinite));
    }
    if !same_value(tag, value, value) {
        return Ok(Some(Why::ValueRepresentation));
    }
    Ok(None)
}

/// py: `_project/project_sql_plan_literals.py:532`
///
/// Exact immutable primitive tags; float.hex preserves the sign of zero.
pub fn same_value(
    tag: ProjectSQLLiteralTag,
    actual: &LiteralValue,
    original: &LiteralValue,
) -> bool {
    use ProjectSQLLiteralTag as T;
    match (tag, actual, original) {
        (T::Bool, LiteralValue::Bool(a), LiteralValue::Bool(b)) => a == b,
        (T::Int, LiteralValue::Int(a), LiteralValue::Int(b)) => a == b,
        (T::Text, LiteralValue::Str(a), LiteralValue::Str(b)) => a == b,
        // Finite floats have equal `hex()` exactly when their bits are equal.
        (T::Float, a, b) => match (a.binary64(), b.binary64()) {
            (Some(a), Some(b)) => a.is_finite() && b.is_finite() && a.to_bits() == b.to_bits(),
            _ => false,
        },
        _ => false,
    }
}

/// The key of [`context_index`]: a site's ref and an expression node.
pub type ContextKey = (Arc<ProjectSQLPlanRef>, NodeId);

/// py: `_project/project_sql_plan_literals.py:551`
pub fn context_index(
    plan: &ProjectSQLPlan,
) -> IndexMap<ContextKey, Arc<ProjectSQLExpressionDemand>> {
    use crate::_project::project_sql_plan::ProjectSQLDemand as D;
    plan.demands
        .iter()
        .filter_map(|demand| match demand {
            D::ProjectSQLExpressionDemand(d) => {
                Some(((d.site.r#ref().clone(), d.expression.raw()), d.clone()))
            }
            _ => None,
        })
        .collect()
}

/// py: `_project/project_sql_plan_literals.py:559`
///
/// Read original typed operation demands in source ancestry order.
pub fn demand_contexts(
    site: &ProjectSQLLiteralSite,
    demands: &IndexMap<ContextKey, Arc<ProjectSQLExpressionDemand>>,
) -> Result<Vec<Arc<ProjectSQLExpressionDemand>>, Raised> {
    let position = &site.position;
    position
        .ancestry
        .iter()
        .map(|(parent, _)| parent.raw())
        .chain([position.literal.raw()])
        .map(|node| {
            demands
                .get(&(position.context_ref.clone(), node))
                .cloned()
                .ok_or_else(key_error)
        })
        .collect()
}

/// py: `_project/project_sql_plan_literals.py:568`
pub fn origin_parts(
    witness: &Witness,
) -> (
    Arc<ProjectSQLLiteralSite>,
    Vec<Arc<ProjectSQLPlanRef>>,
    ProjectSQLOriginProvenance,
) {
    use ProjectSQLLiteralRole as R;
    use ProjectSQLOriginProvenance as P;
    match witness {
        Witness::ProjectSQLLiteralSite(site) => {
            let position = &site.position;
            let provenance = match position.role {
                R::Type => P::TypeProof,
                R::On | R::Where | R::Satisfying | R::Qualify => P::Membership,
                _ => P::Value,
            };
            (site.clone(), vec![position.context_ref.clone()], provenance)
        }
        Witness::ProjectSQLLiteralSlot(slot) => (
            slot.site.clone(),
            vec![slot.site.r#ref.clone()],
            P::TypeProof,
        ),
        Witness::ProjectSQLFixedLiteralValue(value) => (
            value.slot.site.clone(),
            vec![value.slot.r#ref.clone(), value.slot.site.r#ref.clone()],
            P::Value,
        ),
        Witness::ProjectSQLBindUse(r#use) => (
            r#use.slot.site.clone(),
            vec![r#use.slot.r#ref.clone(), r#use.expression.clone()],
            P::GeneratedStructure,
        ),
    }
}

/// What [`build`] adds to a plan (Python returns these as `dataclasses.replace` keywords).
pub struct ProjectSQLLiteralBuild {
    pub literal_policy: ProjectSQLLiteralPolicy,
    pub literal_sites: Vec<Arc<ProjectSQLLiteralSite>>,
    pub literal_slots: Vec<Arc<ProjectSQLLiteralSlot>>,
    pub bind_uses: Vec<Arc<ProjectSQLBindUse>>,
    pub fixed_envelope: Arc<ProjectSQLFixedEnvelope>,
    pub expressions: Vec<ProjectSQLExpression>,
}

/// py: `_project/project_sql_plan_literals.py:601`
pub fn build(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    policy: ProjectSQLLiteralPolicy,
    r#ref: &mut dyn FnMut(ProjectSQLPlanRefKind) -> Arc<ProjectSQLPlanRef>,
) -> Result<ProjectSQLLiteralBuild, Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan_requirements::calls::hit("literals.build");
    use crate::_project::project_sql_plan_expressions::ProjectSQLBoundLiteral;
    use ProjectSQLPlanRefKind as K;
    let (mut sites, mut slots, mut values, mut uses) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut replacements: IndexMap<Arc<ProjectSQLPlanRef>, ProjectSQLExpression> = IndexMap::new();
    let expressions: IndexMap<Arc<ProjectSQLPlanRef>, &ProjectSQLExpression> = plan
        .expressions
        .iter()
        .map(|e| (e.r#ref().clone(), e))
        .collect();
    let actual_positions = positions(ast, plan)?;
    let mut specialized = HashSet::new();
    for position in &actual_positions {
        if classify(ast, position, policy)? == Some(ProjectSQLLiteralReason::Specialized) {
            specialized.insert(position.literal);
        }
    }
    let assertion = || Raised::new("AssertionError", "");
    for position in actual_positions {
        let mut reason = classify(ast, &position, policy)?;
        if reason.is_none() && specialized.contains(&position.literal) {
            reason = Some(ProjectSQLLiteralReason::Specialized);
        }
        let site = Arc::new(ProjectSQLLiteralSite {
            r#ref: r#ref(K::LiteralSite),
            span: ast.get(position.literal).span.clone(),
            disposition: if reason.is_none() {
                ProjectSQLLiteralDisposition::Bound
            } else {
                ProjectSQLLiteralDisposition::PreservedWithReason
            },
            reason,
            position: position.clone(),
        });
        sites.push(site.clone());
        if reason.is_some() {
            continue;
        }
        let (Some(value_type), Some(expression)) =
            (position.value_type.clone(), position.expression.clone())
        else {
            return Err(assertion());
        };
        let tag = ProjectSQLLiteralTag::ALL
            .iter()
            .copied()
            .find(|tag| tag.value() == value_type.resolved_type.name)
            .ok_or_else(|| {
                Raised::value_error(&format!(
                    "{} is not a valid ProjectSQLLiteralTag",
                    pyvalue::repr::repr_str(&pyvalue::PyStr::from(
                        value_type.resolved_type.name.as_str()
                    ))
                ))
            })?;
        let slot = Arc::new(ProjectSQLLiteralSlot {
            r#ref: r#ref(K::LiteralSlot),
            site,
            value_type,
            tag,
        });
        // A date value is a constant read, which never takes a slot.
        let literal_value = ast.get(position.literal).value.clone();
        if matches!(
            literal_value,
            LiteralValue::None | LiteralValue::Date(_) | LiteralValue::DateTime(_)
        ) {
            return Err(assertion());
        }
        let value = Arc::new(ProjectSQLFixedLiteralValue {
            r#ref: r#ref(K::FixedLiteralValue),
            slot: slot.clone(),
            tag,
            value: literal_value,
        });
        let r#use = Arc::new(ProjectSQLBindUse {
            r#ref: r#ref(K::BindUse),
            slot: slot.clone(),
            expression: expression.clone(),
        });
        let original = expressions.get(&expression).ok_or_else(key_error)?;
        replacements.insert(
            original.r#ref().clone(),
            ProjectSQLExpression::ProjectSQLBoundLiteral(Arc::new(ProjectSQLBoundLiteral {
                r#ref: original.r#ref().clone(),
                site: original.site(),
                value_type: original.value_type().clone(),
                expression: position.literal,
                r#use: r#use.clone(),
            })),
        );
        slots.push(slot);
        values.push(value);
        uses.push(r#use);
    }
    Ok(ProjectSQLLiteralBuild {
        literal_policy: policy,
        literal_sites: sites,
        literal_slots: slots.clone(),
        bind_uses: uses,
        fixed_envelope: Arc::new(ProjectSQLFixedEnvelope {
            scope: plan.scope.clone(),
            policy,
            slots,
            values,
        }),
        expressions: plan
            .expressions
            .iter()
            .map(|e| {
                replacements
                    .get(e.r#ref())
                    .cloned()
                    .unwrap_or_else(|| e.clone())
            })
            .collect(),
    })
}
