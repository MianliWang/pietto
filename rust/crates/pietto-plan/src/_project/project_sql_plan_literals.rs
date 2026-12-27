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

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CastExpr, Definition, Expr, Id, LiteralExpr, LiteralOrigin, LiteralValue, NodeId,
    NodeKind, Span, TypeExpr,
};
use pietto_project_core::_project::module_resolution::{
    ProjectResolvedModuleTypeReference, ProjectTypeSourceResolutionSet,
};
use pietto_project_core::_project::window_semantics::WindowDependencyRole;
use pietto_semantic::py::LiteralExprOrParameterRefExpr;
use pietto_semantic::semantic::analyzer::_decimal_precision_scale_fact;
use pietto_semantic::semantic::constant_numbers::ConstantNumber;
use pietto_semantic::semantic::decimal_types::{self, COMPARED, DecimalType, Digits};
use pietto_semantic::semantic::expressions::{_callee_name, _with_digits, counts_as_any_int};
use pietto_semantic::semantic::model::{DecimalPrecisionScale, TypeKind, ValueType, ValueTypeKind};

use crate::_project::project_sql_plan::{
    ProjectSQLOriginProvenance, ProjectSQLPlan, ProjectSQLPlanRef, ProjectSQLPlanRefKind,
    ProjectSQLPort, Raised,
};
use crate::_project::project_sql_plan_aggregation::aggregate_call;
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
    /// An `Int` constant in a Decimal operation: no bound value has its type, any `Int`.
    DeclaredType,
    /// A number whose digits a Decimal type counts, so that another number changes the type.
    CountedDigits,
    /// A number in an operation whose SQL can write an operand twice, or a literal that the query
    /// reads twice, where a bound value is one read.
    RepeatedOperand,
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
        Self::DeclaredType,
        Self::CountedDigits,
        Self::RepeatedOperand,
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
            Self::DeclaredType => "declared_constant_type",
            Self::CountedDigits => "counted_decimal_digits",
            Self::RepeatedOperand => "repeated_operand",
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
    Decimal,
}
impl ProjectSQLLiteralTag {
    pub const ALL: &'static [Self] = &[
        Self::Bool,
        Self::Int,
        Self::Text,
        Self::Float,
        Self::Decimal,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Bool => "Bool",
            Self::Int => "Int",
            Self::Text => "Text",
            Self::Float => "Float",
            Self::Decimal => "Decimal",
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
    /// The types of the expressions around it, its own among them.
    pub types: Arc<IndexMap<Expr, Arc<ValueType>>>,
    pub evidence: ProjectSQLLiteralEvidence,
    pub expression: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl ProjectSQLLiteralPosition {
    /// The literal's value, of the type that it has in its expression.
    #[must_use]
    pub fn value(&self, ast: &Ast) -> LiteralValue {
        let value = &ast.get(self.literal).value;
        match &self.value_type {
            Some(known) => value.typed(&known.resolved_type.name),
            None => value.clone(),
        }
    }

    /// Whether the literal is a read of an `Int` constant that counts as any `Int`.
    #[must_use]
    pub fn counts_as_any_int(&self, ast: &Ast) -> bool {
        matches!((&self.value_type, &ast.get(self.literal).value),
            (Some(known), LiteralValue::Int(value))
                if counts_as_any_int(known, &value.decimal_unlimited()))
    }

    /// The expression that reads the literal under its signs, and which operand of it that is.
    #[must_use]
    pub fn reader(&self) -> Option<(Expr, i64)> {
        (self.ancestry.iter().rev())
            .find(|(parent, _)| !matches!(parent, Expr::UnaryExpr(_)))
            .copied()
    }

    /// Whether a comparison reads the literal, so that its digits are part of no type. A
    /// `value in relation` reads it in the type of the column.
    #[must_use]
    pub fn compared(&self) -> bool {
        self.reader().is_some_and(|(reader, _)| {
            matches!(
                reader,
                Expr::ComparisonExpr(_) | Expr::BetweenExpr(_) | Expr::MembershipExpr(_)
            )
        })
    }

    fn typed(&self, expression: Expr, name: &str) -> bool {
        known_builtin(self.types.get(&expression)).is_some_and(|known| known.name == name)
    }

    /// Whether the digits of the literal are digits of the Decimal that reads it.
    fn counted(&self) -> bool {
        self.reader().is_some_and(|(reader, operand)| {
            self.typed(reader, "Decimal")
                && match reader {
                    Expr::BinaryExpr(_) | Expr::CastExpr(_) => true,
                    Expr::ConditionalExpr(_) => operand != 1,
                    _ => false,
                }
        })
    }

    /// Whether an operation around the literal can write its operands twice on MySQL: a Decimal
    /// `/`, `%` or `Decimal(...)`, and one whose exact value can need more digits than its type
    /// has. A `Decimal` stays in the text of an `Int` or Float `/` or `%` and of a Float `*` too.
    /// PostgreSQL and MySQL SQL writes the value of a `split` chain twice.
    fn repeated(&self, ast: &Ast) -> bool {
        let decimal = matches!(ast.get(self.literal).value, LiteralValue::Decimal(_))
            && self.typed(Expr::LiteralExpr(self.literal), "Decimal");
        self.ancestry.iter().any(|&(around, operand)| {
            let operator = match around {
                Expr::BinaryExpr(id) => ast.get(id).operator.as_str(),
                _ => "",
            };
            let divides = matches!(operator, "/" | "%");
            operand == 0 && self.split(ast, around)
                || decimal && (divides || operator == "*" && self.typed(around, "Float"))
                || self.typed(around, "Decimal")
                    && (divides
                        || matches!(around, Expr::CastExpr(_))
                        || self.checked(ast, around) != Some(false))
        })
    }

    fn digits(&self, operand: Expr) -> Option<DecimalType> {
        (self.types.get(&operand)?.digits.0)
            .or_else(|| self.typed(operand, "Int").then_some(decimal_types::INT))
    }

    /// Whether a chain is a test for each of its bounds, as one BETWEEN would read an exact value and
    /// an exact bound beside a Float as Floats, and binary64 does not keep all their values apart.
    fn split(&self, ast: &Ast, chain: Expr) -> bool {
        let Expr::BetweenExpr(id) = chain else {
            return false;
        };
        let node = ast.get(id);
        let written = |operand: Expr| match operand {
            Expr::LiteralExpr(id) => Some(&ast.get(id).value),
            _ => None,
        };
        let exact = |operand: Expr| {
            !matches!(written(operand), Some(LiteralValue::None))
                && (self.typed(operand, "Int") || self.typed(operand, "Decimal"))
        };
        // An Int constant has the digits that it writes.
        let digits = |operand: Expr| match written(operand) {
            Some(LiteralValue::Int(value)) if self.typed(operand, "Int") => {
                Some(decimal_types::int_literal(&value.decimal_unlimited()))
            }
            _ => self.digits(operand),
        };
        let apart = |bound: Expr| {
            let digits = [digits(node.value), digits(bound)];
            !matches!(digits, [Some(value), Some(bound)] if decimal_types::compare_as_floats(value, bound))
        };
        let bounds = [node.lower, node.upper];
        exact(node.value)
            && bounds.iter().any(|bound| self.typed(*bound, "Float"))
            && bounds.iter().any(|bound| exact(*bound) && apart(*bound))
    }

    /// Whether the exact value of a Decimal expression can have more digits than its type: None
    /// where the digits of an operand are not known.
    fn checked(&self, ast: &Ast, expression: Expr) -> Option<bool> {
        let digits = |operand| self.digits(operand);
        match expression {
            Expr::BinaryExpr(id) => {
                let node = ast.get(id);
                let (left, right) = (digits(node.left)?, digits(node.right)?);
                let computed = decimal_types::arithmetic(&node.operator, left, right)?.ok()?;
                Some(computed.checked)
            }
            Expr::ConditionalExpr(id) => {
                let node = ast.get(id);
                let branches = [digits(node.when_true)?, digits(node.when_false)?];
                Some(decimal_types::branches(&branches).checked)
            }
            _ => Some(false),
        }
    }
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
    /// The type (precision, scale) of a Decimal that is part of a value; None for a compared one,
    /// and for another tag.
    pub decimal: Option<(i64, i64)>,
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

/// The type expression `first` and the ones that its aliases name, each with its retained
/// resolution.
fn alias_chain(
    ast: &Ast,
    types: &ProjectTypeSourceResolutionSet,
    first: Id<TypeExpr>,
) -> Result<
    Vec<(
        Id<TypeExpr>,
        Option<Arc<ProjectResolvedModuleTypeReference>>,
    )>,
    Raised,
> {
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as D;
    let mut found = Vec::new();
    let mut expression = Some(first);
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
        // Read an already selected edge; no resolve/infer/compose call.
        let symbol = (resolution.as_ref()).and_then(|r| r.direct_symbol.as_ref());
        expression = symbol.and_then(|symbol| match &symbol.target_occurrence.definition {
            D::Definition(Definition::TypeDef(definition)) => Some(ast.get(*definition).base),
            _ => None,
        });
        found.push((current, resolution));
    }
    Ok(found)
}

/// py: `_project/project_sql_plan_literals.py:248`
///
/// Only types consumed by reached source fields; follow retained alias links.
pub fn type_arguments(ast: &Ast, plan: &ProjectSQLPlan) -> Result<Vec<TypeArgument>, Raised> {
    let types = type_resolutions(plan);
    let mut found = Vec::new();
    for port in &plan.source_ports {
        let Some(field) = port.field.evidence.field_def else {
            continue;
        };
        for (current, resolution) in alias_chain(ast, &types, ast.get(field).type_expr)? {
            for argument in &ast.get(current).arguments {
                found.push((port.clone(), ast.get(*argument).value, resolution.clone()));
            }
        }
    }
    Ok(found)
}

fn type_resolutions(plan: &ProjectSQLPlan) -> Arc<ProjectTypeSourceResolutionSet> {
    let root = plan.scope.analysis_bundle.root();
    let authority = &root.base_plan.attribution._authority;
    authority.type_source_resolutions.clone()
}

/// The digits of each value of the plan that a declared Decimal column or a number gives them, by
/// its reference. The types of a project's expressions leave out the digits of its columns.
fn declared_digits(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    expressions: &IndexMap<(Arc<ProjectSQLPlanRef>, NodeId), &ProjectSQLExpression>,
) -> Result<HashMap<Arc<ProjectSQLPlanRef>, DecimalType>, Raised> {
    let types = type_resolutions(plan);
    let mut known: HashMap<Arc<ProjectSQLPlanRef>, DecimalType> = HashMap::new();
    for port in &plan.source_ports {
        let Some(field) = port.field.evidence.field_def else {
            continue;
        };
        let chain = alias_chain(ast, &types, ast.get(field).type_expr)?;
        let Some((expression, Some(_))) = chain.last() else {
            continue;
        };
        if let (Some(digits), None) = _decimal_precision_scale_fact(ast, *expression) {
            let DecimalPrecisionScale { precision, scale } = *digits;
            known.insert(port.r#ref.clone(), DecimalType { precision, scale });
        }
    }
    // Where each port gets its value.
    let producer = |port: &Arc<ProjectSQLPort>| {
        let producer = port.producer_port.clone();
        producer.map(|producer| (port.r#ref.clone(), producer))
    };
    let sources: HashMap<Arc<ProjectSQLPlanRef>, Arc<ProjectSQLPlanRef>> = (plan
        .stage_ports
        .iter())
    .map(|port| (port.r#ref.clone(), port.source.clone()))
    .chain((plan.join_ports.iter()).map(|port| (port.r#ref.clone(), port.source.clone())))
    .chain(plan.input_ports.iter().filter_map(producer))
    .chain((plan.projections.iter()).map(|item| (item.export.clone(), item.expression.clone())))
    .chain(
        (plan.aggregate_projections.iter()).map(|item| (item.export.clone(), item.input.clone())),
    )
    .chain((plan.window_projections.iter()).map(|item| (item.export.clone(), item.input.clone())))
    .chain((plan.group_keys.iter()).map(|key| (key.r#ref.clone(), key.input.clone())))
    .collect();
    // The function of each aggregate and window, and the value of its first argument.
    let mut computed: HashMap<Arc<ProjectSQLPlanRef>, (String, Arc<ProjectSQLPlanRef>)> =
        HashMap::new();
    for item in &plan.aggregates {
        if let Some(value) = item.arguments.first() {
            let name = _callee_name(ast, aggregate_call(ast, &item.source));
            computed.insert(item.r#ref.clone(), (name, value.clone()));
        }
    }
    let mut values: HashMap<_, Vec<_>> = HashMap::new();
    for read in &plan.window_uses {
        if matches!(
            read.role,
            WindowDependencyRole::WindowArgument | WindowDependencyRole::WindowDefault
        ) {
            values.entry(&read.window).or_default().push(read);
        }
    }
    for item in &plan.windows {
        let call = ast.get(item.effective).call;
        // The default of a `lag` or a `lead` is another value.
        if let Some([read]) = values.get(&item.r#ref).map(Vec::as_slice)
            && let Some(value) = &read.input
            && Some(&read.expression) == ast.get(call).arguments.first()
        {
            let name = item.function.name.clone();
            computed.insert(item.r#ref.clone(), (name, value.clone()));
        }
    }
    let mut rest = &plan.expressions[..];
    while let Some(first) = rest.first() {
        // A site's expressions stand parents first, and a site after those that it reads.
        let site = first.site().r#ref().clone();
        let end = (rest.iter())
            .position(|item| *item.site().r#ref() != site)
            .unwrap_or(rest.len());
        let (expressions_of_site, after) = rest.split_at(end);
        rest = after;
        for item in expressions_of_site.iter().rev() {
            let digits = |operand: Expr| {
                let operand = expressions.get(&(site.clone(), operand.raw()))?;
                known.get(operand.r#ref()).copied()
            };
            let value_type = item.value_type();
            let name = known_builtin(Some(value_type)).map(|builtin| builtin.name.as_str());
            let found = match (name, item) {
                (Some("Int" | "Decimal"), _) if value_type.digits.0.is_some() => {
                    value_type.digits.0
                }
                (Some("Int"), _) => Some(decimal_types::INT),
                (Some("Decimal"), ProjectSQLExpression::ProjectSQLUnary(node)) => {
                    digits(ast.get(node.expression).operand)
                }
                (Some("Decimal"), ProjectSQLExpression::ProjectSQLBinary(node)) => {
                    let node = ast.get(node.expression);
                    digits(node.left)
                        .zip(digits(node.right))
                        .and_then(|(left, right)| {
                            decimal_types::arithmetic(&node.operator, left, right)?.ok()
                        })
                        .map(|computed| computed.digits)
                }
                (Some("Decimal"), ProjectSQLExpression::ProjectSQLConditional(node)) => {
                    let node = ast.get(node.expression);
                    digits(node.when_true)
                        .zip(digits(node.when_false))
                        .map(|(yes, no)| decimal_types::branches(&[yes, no]).digits)
                }
                (Some("Decimal"), ProjectSQLExpression::ProjectSQLScalarCall(node)) => {
                    let call = ast.get(node.expression);
                    let values: Option<Vec<_>> =
                        call.arguments.iter().map(|value| digits(*value)).collect();
                    match (_callee_name(ast, node.expression).as_str(), values) {
                        ("abs", Some(values)) => values.first().copied(),
                        ("coalesce" | "nullif" | "max" | "min", Some(values)) => {
                            Some(decimal_types::branches(&values).digits)
                        }
                        _ => None,
                    }
                }
                (Some("Decimal"), _) => {
                    let mut port = item.port();
                    let (mut found, mut sums) = (None, 0);
                    // A port reads one that the plan made before it.
                    for _ in 0..=sources.len() + computed.len() {
                        let Some(at) = port else { break };
                        if let Some(digits) = known.get(at) {
                            found = Some(*digits);
                            break;
                        }
                        port = match computed.get(at) {
                            None => sources.get(at),
                            Some((name, value)) => match name.as_str() {
                                "sum" => {
                                    sums += 1;
                                    Some(value)
                                }
                                "max" | "min" | "first_value" | "last_value" | "lag" | "lead" => {
                                    Some(value)
                                }
                                _ => None,
                            },
                        };
                    }
                    for _ in 0..sums {
                        found = found.map(|value| decimal_types::sum(value).digits);
                    }
                    found
                }
                _ => None,
            };
            if let Some(found) = found {
                known.insert(item.r#ref().clone(), found);
            }
        }
    }
    Ok(known)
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
        E::Order => R::Order,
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
    // A projected key's literals are its site's.
    for item in plan.order_items.iter().filter(|item| !item.projected()) {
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
    let mut digits = None;
    for (definition, entries) in roots {
        for mut root in entries {
            let Some(expression) = root.expression else {
                return Err(Raised::value_error(
                    "Unsupported literal expression: NoneType",
                ));
            };
            let literals = literal_nodes(ast, expression, &root.leaves)?;
            let number = |(literal, _): &(Id<LiteralExpr>, _)| {
                let value = &ast.get(*literal).value;
                matches!(value, LiteralValue::Int(_) | LiteralValue::Decimal(_))
            };
            if let Some(consumer) = root.consumer.as_ref()
                && literals.iter().any(number)
            {
                let digits = match &digits {
                    Some(digits) => digits,
                    None => digits.insert(declared_digits(ast, plan, &expressions)?),
                };
                for (node, value_type) in &mut root.types {
                    if value_type.resolved_type.name == "Decimal"
                        && value_type.digits.0.is_none()
                        && let Some(value) = expressions.get(&(consumer.clone(), node.raw()))
                        && let Some(found) = digits.get(value.r#ref())
                    {
                        let held = Digits(Some(*found), value_type.digits.1);
                        *value_type = _with_digits(value_type.clone(), held);
                    }
                }
            }
            let types = Arc::new(std::mem::take(&mut root.types));
            for (literal, ancestry) in literals {
                let owner = match &root.owner {
                    Some(owner) => owner.clone(),
                    None => crate::_project::project_sql_plan::entry_owner(
                        &definitions.get(&definition).ok_or_else(key_error)?.entry,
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
                    value_type: types.get(&Expr::LiteralExpr(literal)).cloned(),
                    types: types.clone(),
                    evidence: root.evidence.clone(),
                    expression,
                }));
            }
        }
    }
    Ok(found)
}

/// `site.occurrence.expression` of a LET binding, WHERE clause, SELECT item or ORDER BY key.
fn occurrence_expression(
    ast: &Ast,
    occurrence: &crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem,
) -> Expr {
    use crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as O;
    match occurrence {
        O::LetBinding(id) => ast.get(*id).expression,
        O::WhereClause(id) => ast.get(*id).expression,
        O::SelectItem(id) => ast.get(*id).expression,
        O::OrderItem(id) => ast.get(*id).expression,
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
            if known_builtin(position.value_type.as_ref()).is_some()
                || (position.value_type.as_ref()).is_some_and(|of| {
                    of.kind == ValueTypeKind::Known && of.resolved_type.kind == TypeKind::Enum
                })
            {
                Why::TypedNull
            } else {
                Why::Null
            },
        ));
    }
    if position.counts_as_any_int(ast) {
        return Ok(Some(Why::DeclaredType));
    }
    if policy == ProjectSQLLiteralPolicy::PreserveLiterals {
        return Ok(Some(Why::Policy));
    }
    // A signed minimum has no positive Int operand to substitute for
    // the digit token. An existing slot rebound to the same number has
    // an ordinary source literal and must keep its position.
    // SQL holds the number itself where its value also stands in another number.
    if (matches!(value, LiteralValue::Int(n) if n.digit_count() == 19 && *n == i64::MIN.into())
        && ast.replaced_literal(position.literal.raw()).is_none())
        || ast
            .literal_origin(position.literal.raw())
            .is_some_and(LiteralOrigin::is_fixed)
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
    if tag == ProjectSQLLiteralTag::Decimal && position.compared() {
        let DecimalType { precision, scale } = COMPARED;
        let number = ConstantNumber::literal(value);
        if number.is_none_or(|number| number.misfit(precision, scale).is_some()) {
            return Ok(Some(Why::ValueRepresentation));
        }
    }
    if tag == ProjectSQLLiteralTag::Int && position.counted() {
        return Ok(Some(Why::CountedDigits));
    }
    Ok(position.repeated(ast).then_some(Why::RepeatedOperand))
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
        (T::Decimal, LiteralValue::Decimal(a), LiteralValue::Decimal(b)) => {
            let number = |value: &pyvalue::decimal::PyDecimal| {
                ConstantNumber::literal(&LiteralValue::Decimal(value.clone().into()))
            };
            a.as_tuple() == b.as_tuple() && number(a).is_some()
        }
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

/// Where the constants stand that the SQL reads in its text and that are no [`positions`] of a
/// literal: a digit in the type of a `Decimal(...)`, of a parameter or of a VALUES column, and an
/// argument of a table function.
pub fn text_places<'a>(ast: &'a Ast, plan: &'a ProjectSQLPlan) -> impl Iterator<Item = &'a Span> {
    use crate::py::ProjectValuesRelationOrProjectTableFunctionRelation as Relation;
    let casts = (plan.expressions.iter())
        .filter_map(|expression| ast.cast::<CastExpr>(expression.node()))
        .map(|cast| ast.get(cast).target);
    let parameters = (plan.parameters.iter()).map(|read| ast.get(read.declaration).r#type);
    let mut types: Vec<_> = casts.chain(parameters).collect();
    let mut values = Vec::new();
    for body in &plan.values_bodies {
        match &body.relation {
            Relation::ProjectValuesRelation(relation) => {
                let columns = &ast.get(ast.get(relation.definition).body).columns;
                types.extend(columns.iter().map(|column| ast.get(*column).r#type));
            }
            Relation::ProjectTableFunctionRelation(relation) => {
                let from = ast.get(relation.definition).source;
                values.extend(&ast.get(ast.get(from).call).arguments);
            }
        }
    }
    let digits = types.into_iter().flat_map(|of| &ast.get(of).arguments);
    (values.into_iter().copied())
        .chain(digits.map(|digit| ast.get(*digit).value))
        .filter_map(|value| match value {
            Expr::UnaryExpr(sign) => ast.cast(ast.get(sign).operand.raw()),
            _ => ast.cast(value.raw()),
        })
        .flat_map(|literal| ast.declared_places(literal))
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
    let mut reads: BTreeMap<_, usize> = BTreeMap::new();
    let mut reasons = Vec::with_capacity(actual_positions.len());
    for position in &actual_positions {
        let reason = classify(ast, position, policy)?;
        if reason == Some(ProjectSQLLiteralReason::Specialized) {
            specialized.insert(position.literal);
        }
        if policy == ProjectSQLLiteralPolicy::BindSafeLiterals {
            *reads
                .entry(ast.written_literal(position.literal))
                .or_default() += 1;
        }
        reasons.push(reason);
    }
    // The constants and the literals of a `def` that a read has in the text: so has each read.
    let mut kept: BTreeSet<_> = text_places(ast, plan).collect();
    for (position, reason) in actual_positions.iter().zip(&mut reasons) {
        if reason.is_none() && specialized.contains(&position.literal) {
            *reason = Some(ProjectSQLLiteralReason::Specialized);
        }
        if reason.is_none() && reads.get(&ast.written_literal(position.literal)) != Some(&1) {
            *reason = Some(ProjectSQLLiteralReason::RepeatedOperand);
        }
        if reason.is_some() {
            kept.extend(ast.declared_places(position.literal));
        }
    }
    let assertion = || Raised::new("AssertionError", "");
    for (position, mut reason) in actual_positions.into_iter().zip(reasons) {
        if reason.is_none()
            && (ast.declared_places(position.literal).iter()).any(|place| kept.contains(place))
        {
            reason = Some(ProjectSQLLiteralReason::RepeatedOperand);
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
        let decimal = (tag == ProjectSQLLiteralTag::Decimal && !position.compared())
            .then(|| value_type.digits.0.ok_or_else(assertion))
            .transpose()?
            .map(|digits| (digits.precision, digits.scale));
        let slot = Arc::new(ProjectSQLLiteralSlot {
            r#ref: r#ref(K::LiteralSlot),
            site,
            value_type,
            tag,
            decimal,
        });
        // A date value is a constant read, which never takes a slot.
        let literal_value = position.value(ast);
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
