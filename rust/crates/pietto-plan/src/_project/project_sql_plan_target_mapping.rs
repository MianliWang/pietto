//! Mirror of `pietto._project.project_sql_plan_target_mapping` (`src/pietto/_project/project_sql_plan_target_mapping.py`, 1012 lines; Pietto 191f0eed).
//!
//! Closed compiler subpropositions; original plan requirements remain mandatory.
#![allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity): interior mutability never moves a key
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::HashMap;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Expr, NameOrDotted};
use pietto_ir::ir::model::SymbolNamespace;
use pietto_project_core::_project::model::{
    ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowField,
};
use pietto_semantic::semantic::capability_facts::{CapabilityDomain as D, CapabilityKey};
use pietto_semantic::semantic::model::{ResolvedType, TypeKind, ValueType, ValueTypeKind};

use crate::_project::project_sql_plan::{ProjectSQLDemand, ProjectSQLPlanRef, Raised};
use crate::_project::project_sql_plan_aggregation as agg;
use crate::_project::project_sql_plan_expressions::{
    ProjectSQLExpression, ProjectSQLExpressionDemand, ProjectSQLExpressionRole,
};
use crate::_project::project_sql_plan_literals::ProjectSQLLiteralRequirement;
use crate::_project::project_sql_plan_requirements::{
    ProjectSQLDemandEntry, ProjectSQLDemandSubkind,
};
use crate::_project::project_sql_plan_windows as win;
use crate::py::MappingGapOrProjectSQLLiteralRequirement as Gap;

/// `{e.ref: e for e in plan.expressions}`, the lookup the mapping reads.
pub type Expressions = HashMap<Arc<ProjectSQLPlanRef>, ProjectSQLExpression>;

/// py: `_project/project_sql_plan_target_mapping.py:49`
/// `type(expr) in _KNOWN_EXPRESSIONS`.
pub fn _known_expression(expr: Expr) -> bool {
    matches!(
        expr,
        Expr::LiteralExpr(_)
            | Expr::NameExpr(_)
            | Expr::DottedNameExpr(_)
            | Expr::CallExpr(_)
            | Expr::UnaryExpr(_)
            | Expr::ConditionalExpr(_)
            | Expr::MembershipExpr(_)
            | Expr::RelationExistsExpr(_)
            | Expr::AnyExpr(_)
            | Expr::RelationScalarExpr(_)
            | Expr::RelationMembershipExpr(_)
            | Expr::CapturedFieldExpr(_)
            | Expr::CastExpr(_)
            | Expr::BinaryExpr(_)
            | Expr::ComparisonExpr(_)
            | Expr::BetweenExpr(_)
            | Expr::IsNullExpr(_)
            | Expr::WindowExpr(_)
            | Expr::ParameterRefExpr(_)
    )
}

/// py: `_project/project_sql_plan_target_mapping.py:74`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropositionKind {
    /// `SOURCE_FAMILY`
    SourceFamily,
    /// `TYPE`
    Type,
    /// `SCALAR`
    Scalar,
    /// `LITERAL`
    Literal,
    /// `AGGREGATE`
    Aggregate,
    /// `WINDOW`
    Window,
    /// `RESIDUAL`
    Residual,
}
impl PropositionKind {
    pub const ALL: &'static [Self] = &[
        Self::SourceFamily,
        Self::Type,
        Self::Scalar,
        Self::Literal,
        Self::Aggregate,
        Self::Window,
        Self::Residual,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::SourceFamily => "source_family",
            Self::Type => "compiler_type_identity",
            Self::Scalar => "compiler_expression_result",
            Self::Literal => "compiler_literal_result",
            Self::Aggregate => "compiler_aggregate_signature",
            Self::Window => "compiler_window_signature",
            Self::Residual => "remaining_original_requirement",
        }
    }
}
impl PartialOrd for PropositionKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PropositionKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_target_mapping.py:84`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MappingGap {
    /// `SOURCE`
    Source,
    /// `EXPORT`
    Export,
    /// `EXPRESSION`
    Expression,
    /// `STAGE`
    Stage,
    /// `FILTER`
    Filter,
    /// `SCOPE`
    Scope,
    /// `JOIN`
    Join,
    /// `AGGREGATE`
    Aggregate,
    /// `WINDOW`
    Window,
    /// `RESULT`
    Result,
    /// `SET`
    Set,
    /// `VALUES`
    Values,
    /// `COLLECTION`
    Collection,
    /// `TYPE_UNMODELED`
    TypeUnmodeled,
    /// `SCALAR_UNMODELED`
    ScalarUnmodeled,
    /// `AGGREGATE_UNMODELED`
    AggregateUnmodeled,
    /// `WINDOW_UNMODELED`
    WindowUnmodeled,
}
impl MappingGap {
    pub const ALL: &'static [Self] = &[
        Self::Source,
        Self::Export,
        Self::Expression,
        Self::Stage,
        Self::Filter,
        Self::Scope,
        Self::Join,
        Self::Aggregate,
        Self::Window,
        Self::Result,
        Self::Set,
        Self::Values,
        Self::Collection,
        Self::TypeUnmodeled,
        Self::ScalarUnmodeled,
        Self::AggregateUnmodeled,
        Self::WindowUnmodeled,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Source => "source_locator_connection_and_realization",
            Self::Export => "exact_export_representation_nullability_and_provenance",
            Self::Expression => "typed_operands_null_comparison_collation_effect_and_lowering",
            Self::Stage => "exact_stage_value_representation_and_availability",
            Self::Filter => "sql_true_only_retention_in_original_clause",
            Self::Scope => "original_predecessor_inputs_exports_and_evaluation_scope",
            Self::Join => "original_join_kind_fields_scope_or_proof_requirement",
            Self::Aggregate => "original_group_empty_input_comparison_projection_or_risk",
            Self::Window => "original_window_inputs_policy_projection_and_lowering",
            Self::Result => "original_result_boundary_equivalence_order_limit_or_export",
            Self::Set => "original_set_operation_properties_membership_or_positional_types",
            Self::Values => "original_values_rows_declared_column_types_and_static_bounds",
            Self::Collection => "original_collection_bag_order_presence_and_children",
            Self::TypeUnmodeled => "no_exact_type_catalog_schema",
            Self::ScalarUnmodeled => "no_exact_scalar_schema_for_original_typed_expression",
            Self::AggregateUnmodeled => "no_direct_field_signature_mapping_for_original_argument",
            Self::WindowUnmodeled => "no_exact_window_signature_schema",
        }
    }
}
impl PartialOrd for MappingGap {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for MappingGap {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_target_mapping.py:104`
pub use crate::_project::project_sql_plan_target_mapping::PropositionKind as K;

/// py: `_project/project_sql_plan_target_mapping.py:105`
pub use crate::_project::project_sql_plan_requirements::ProjectSQLDemandFamily as F;

/// py: `_project/project_sql_plan_target_mapping.py:107`
/// `RESIDUALS.get(family)`. This closed table is deliberately independent of
/// the report's future taxonomy.
pub fn residual(family: F) -> Option<MappingGap> {
    Some(match family {
        F::Source => MappingGap::Source,
        F::Export => MappingGap::Export,
        F::Expression => MappingGap::Expression,
        F::StageValue => MappingGap::Stage,
        F::Filter => MappingGap::Filter,
        F::Scope => MappingGap::Scope,
        F::Join => MappingGap::Join,
        F::Aggregate => MappingGap::Aggregate,
        F::Window => MappingGap::Window,
        F::Result => MappingGap::Result,
        F::Set => MappingGap::Set,
        F::Values => MappingGap::Values,
        F::Collection => MappingGap::Collection,
        F::Literal => return None,
    })
}

/// `str(KeyError(F.LITERAL))`: `RESIDUALS[F.LITERAL]` misses.
fn _literal_residual_miss() -> Raised {
    Raised::new(
        "KeyError",
        "<ProjectSQLDemandFamily.LITERAL: 'fixed_literal_transport'>",
    )
}

/// py: `_project/project_sql_plan_target_mapping.py:124`
pub const LITERAL_GAPS: [ProjectSQLLiteralRequirement; 5] = [
    ProjectSQLLiteralRequirement::DataType,
    ProjectSQLLiteralRequirement::Nullability,
    ProjectSQLLiteralRequirement::RangePrecision,
    ProjectSQLLiteralRequirement::OperatorOperand,
    ProjectSQLLiteralRequirement::CollationOverload,
];

/// py: `_project/project_sql_plan_target_mapping.py:133`
/// `SUPPORTED_SUBKINDS[family.value]` without its `None` member: only the
/// source and export families admit (exactly) no subkind.
pub fn supported_subkinds(family: F) -> &'static [&'static str] {
    match family {
        F::Source | F::Export => &[],
        F::Expression => &[
            "select",
            "let",
            "where",
            "match",
            "aggregate_argument",
            "satisfying",
            "qualify",
            "order",
        ],
        F::StageValue => &["input", "export"],
        F::Scope => &[
            "projection",
            "let",
            "where",
            "aggregate",
            "satisfying",
            "window",
            "qualify",
        ],
        F::Result => &[
            "result_value_representation",
            "canonical_result_image",
            "result_scope_and_membership",
            "visible_row_quotient",
            "field_equivalence_nulls_and_type_sources",
            "relation_order_scope",
            "order_direction_nulls_and_ties",
            "order_expression_type_and_operands",
            "order_value_use",
            "pending_strict_fd_order_realization",
            "static_row_count_upper_bound",
        ],
        F::Filter => &["where", "satisfying", "qualify"],
        F::Literal => &["Int", "Float", "Bool", "Text", "Decimal"],
        F::Join => &[
            "join_rows",
            "match_input",
            "match_field",
            "output_field",
            "post_match_scope",
            "single_match",
            "relationship_equality",
            "proof_context",
        ],
        F::Aggregate => &[
            "grouping_and_empty_input",
            "group_comparison",
            "aggregate_operation",
            "result_projection",
            "retained_risk",
        ],
        F::Window => &[
            "input_bag_and_result",
            "input_use",
            "frame_modifiers_named_components",
            "result_projection",
            "argument",
        ],
        F::Set => &[
            "set_operation_quantifier_multiplicity_and_membership",
            "set_properties_and_row_domain",
            "set_whole_row_equivalence",
            "set_operand_membership",
            "set_input_type_null_and_representation",
            "set_positional_column_and_value_sources",
        ],
        F::Values => &[
            "values_fixed_rows_within_static_bounds",
            "values_declared_column_type_and_nullability",
        ],
        F::Collection => &[
            "collect_completed_bag_per_parent_row",
            "collect_element_order_from_producer_order",
            "collect_container_and_child_fields",
            "unnest_child_rows_and_left_placeholder",
            "unnest_source_field_and_children",
        ],
    }
}

/// py: `_project/project_sql_plan_target_mapping.py:235`
/// The entry, demand (`SUPPORTED_VARIANTS` names every demand variant) and
/// family classes are closed by type; only the subkind is checked.
pub fn _supported_entry(entry: &ProjectSQLDemandEntry) -> bool {
    match entry.subkind.value() {
        None => matches!(entry.family, F::Source | F::Export),
        Some(value) => supported_subkinds(entry.family).contains(&value),
    }
}

/// py: `_project/project_sql_plan_target_mapping.py:246`
pub struct ProjectSQLTargetProposition {
    pub kind: crate::_project::project_sql_plan_target_mapping::PropositionKind,
    pub witness: crate::_project::project_sql_plan::ProjectSQLDemand,
    pub key: Option<std::sync::Arc<pietto_semantic::semantic::capability_facts::CapabilityKey>>,
    pub gap: Option<crate::py::MappingGapOrProjectSQLLiteralRequirement>,
}
impl PartialEq for ProjectSQLTargetProposition {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLTargetProposition {}
impl std::hash::Hash for ProjectSQLTargetProposition {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// The original type evidence a demand carries (`type_evidence`'s result).
#[derive(Clone, Copy)]
pub enum TypeEvidence<'a> {
    ProjectResolvedType(&'a ProjectResolvedType),
    ProjectRowField(&'a ProjectRowField),
    ValueType(&'a ValueType),
}

/// py: `_project/project_sql_plan_target_mapping.py:253`
/// Read original evidence only; no type resolution or conversion.
pub fn type_evidence(demand: &ProjectSQLDemand) -> Option<TypeEvidence<'_>> {
    use crate::py::ProjectRowFieldOrValueType as T;
    match demand {
        ProjectSQLDemand::ProjectSQLExportRepresentationDemand(d) => {
            Some(TypeEvidence::ProjectResolvedType(&d.logical_type))
        }
        ProjectSQLDemand::ProjectSQLStageValueDemand(d) => Some(match &d.type_evidence {
            T::ProjectRowField(v) => TypeEvidence::ProjectRowField(v),
            T::ValueType(v) => TypeEvidence::ValueType(v),
        }),
        ProjectSQLDemand::ProjectSQLLiteralDemand(d) => {
            Some(TypeEvidence::ValueType(&d.r#use.slot.value_type))
        }
        ProjectSQLDemand::ProjectSQLWindowDemand(d) => match &d.witness {
            win::Witness::ProjectSQLWindowArgument(a) => {
                a.value_type.as_deref().map(TypeEvidence::ValueType)
            }
            _ => None,
        },
        _ => None,
    }
}

/// A resolved type of either model (`_resolved`'s result when it is one).
#[derive(Clone, Copy)]
pub enum Resolved<'a> {
    ResolvedType(&'a ResolvedType),
    ProjectResolvedType(&'a ProjectResolvedType),
}
impl<'a> Resolved<'a> {
    /// `resolved.name` of a BUILTIN type.
    fn builtin(self) -> Option<&'a str> {
        match self {
            Self::ResolvedType(r) => (r.kind == TypeKind::Builtin).then_some(r.name.as_str()),
            Self::ProjectResolvedType(r) => {
                (r.kind == ProjectResolvedTypeKind::Builtin).then_some(r.name.as_str())
            }
        }
    }

    /// The `declaration_kind` subject of an alias, enum or shape type.
    fn declaration(self) -> Option<&'static str> {
        match self {
            Self::ResolvedType(r) => match r.kind {
                TypeKind::TypeAlias => Some("type_alias"),
                TypeKind::Enum => Some("enum"),
                TypeKind::Shape => Some("shape"),
                _ => None,
            },
            Self::ProjectResolvedType(r) => match r.kind {
                ProjectResolvedTypeKind::TypeAlias => Some("type_alias"),
                ProjectResolvedTypeKind::Enum => Some("enum"),
                ProjectResolvedTypeKind::Shape => Some("shape"),
                _ => None,
            },
        }
    }
}

/// py: `_project/project_sql_plan_target_mapping.py:267`
pub fn _resolved(value: Option<TypeEvidence<'_>>) -> Option<Resolved<'_>> {
    Some(match value? {
        TypeEvidence::ValueType(v) => Resolved::ResolvedType(&v.resolved_type),
        TypeEvidence::ProjectRowField(v) => Resolved::ProjectResolvedType(&v.resolved_type),
        TypeEvidence::ProjectResolvedType(v) => Resolved::ProjectResolvedType(v),
    })
}

/// py: `_project/project_sql_plan_target_mapping.py:273`
pub fn _builtin(value: Option<TypeEvidence<'_>>) -> Option<&str> {
    if let Some(TypeEvidence::ValueType(v)) = value
        && v.kind != ValueTypeKind::Known
    {
        return None;
    }
    _resolved(value)?.builtin()
}

/// `_builtin(value)` of a `ValueType`.
fn builtin_of(value: &ValueType) -> Option<&str> {
    _builtin(Some(TypeEvidence::ValueType(value)))
}

/// `CapabilityKey(domain, subject, operation, operands, context)`.
fn key(
    domain: D,
    subject: &str,
    operation: &str,
    operands: &[&str],
    context: &str,
) -> Result<Option<Arc<CapabilityKey>>, Raised> {
    let key = CapabilityKey::new(
        domain,
        Some(subject),
        Some(operation),
        operands,
        Some(context),
        None,
        None,
    )?;
    Ok(Some(Arc::new(key)))
}

/// Whether `key` is that key (the validators' field-by-field comparison).
fn is_key(
    key: Option<&CapabilityKey>,
    domain: D,
    subject: &str,
    operation: &str,
    operands: &[&str],
    context: &str,
) -> bool {
    key.is_some_and(|k| {
        k.domain == domain
            && k.subject.as_deref() == Some(subject)
            && k.operation.as_deref() == Some(operation)
            && k.operands
                .iter()
                .map(String::as_str)
                .eq(operands.iter().copied())
            && k.context.as_deref() == Some(context)
    })
}

/// py: `_project/project_sql_plan_target_mapping.py:287`
pub fn _type_key(value: Option<TypeEvidence<'_>>) -> Result<Option<Arc<CapabilityKey>>, Raised> {
    if let Some(name) = _builtin(value) {
        return key(
            D::LogicalType,
            name,
            "catalog_membership",
            &[],
            "builtin_registry",
        );
    }
    match _resolved(value).and_then(Resolved::declaration) {
        Some(subject) => key(
            D::LogicalType,
            subject,
            "declaration_kind",
            &[],
            "semantic_model",
        ),
        None => Ok(None),
    }
}

/// The LITERAL subject of a builtin literal type name.
fn literal_subject(name: &str) -> Option<&'static str> {
    match name {
        "Bool" => Some("boolean"),
        "Int" => Some("integer"),
        "Float" => Some("float"),
        "Text" => Some("text"),
        _ => None,
    }
}

/// py: `_project/project_sql_plan_target_mapping.py:314`
pub fn _literal_key(value: &ValueType) -> Result<Option<Arc<CapabilityKey>>, Raised> {
    let Some(name) = builtin_of(value) else {
        return Ok(None);
    };
    let Some(subject) = literal_subject(name) else {
        return Ok(None);
    };
    key(
        D::Literal,
        subject,
        "result",
        &[name, value.nullability.value()],
        "expression",
    )
}

/// `ValueError(f"Unsupported scalar expression: {type(expr).__name__}")`.
fn _unsupported(expr: Expr) -> Raised {
    Raised::value_error(&format!(
        "Unsupported scalar expression: {}",
        expr.kind().name()
    ))
}

/// A CallExpr aggregate argument naming `lower`, `trim`, `len` or `matches`.
fn _aggregate_argument_call<'a>(
    ast: &'a Ast,
    demand: &ProjectSQLExpressionDemand,
) -> Option<&'a str> {
    let Expr::CallExpr(call) = demand.expression else {
        return None;
    };
    if demand.site.role() != ProjectSQLExpressionRole::AggregateArgument {
        return None;
    }
    let NameOrDotted::NameExpr(callee) = ast.get(call).callee else {
        return None;
    };
    let name = ast.get(callee).name.as_str();
    matches!(name, "lower" | "trim" | "len" | "matches").then_some(name)
}

/// `(*operands[1:], result, "unknown")`.
fn call_operands<'a>(operands: &[&'a str], result: &'a str) -> Vec<&'a str> {
    [&operands[1..], &[result, "unknown"]].concat()
}

/// py: `_project/project_sql_plan_target_mapping.py:331`
pub fn _scalar_key(
    ast: &Ast,
    demand: &ProjectSQLExpressionDemand,
    expressions: &Expressions,
) -> Result<Option<Arc<CapabilityKey>>, Raised> {
    let expr = demand.expression;
    if !_known_expression(expr) {
        return Err(_unsupported(expr));
    }
    let result = builtin_of(&demand.value_type);
    let operands: Vec<Option<&str>> = demand.operand_types.iter().map(|v| builtin_of(v)).collect();
    if matches!(expr, Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_)) {
        return _literal_key(&demand.value_type);
    }
    let Some(result) = result else {
        return Ok(None);
    };
    match expr {
        Expr::ComparisonExpr(id) => {
            return key(
                D::Comparison,
                "Expression",
                &ast.get(id).operator,
                &["Expression", result, "unknown"],
                "expression",
            );
        }
        Expr::IsNullExpr(id) => {
            let operation = if ast.get(id).negated {
                "is not null"
            } else {
                "is null"
            };
            return key(
                D::NullTest,
                "Expression",
                operation,
                &[result, "non_null"],
                "expression",
            );
        }
        Expr::BetweenExpr(_)
            if demand
                .operand_types
                .iter()
                .all(|v| v.kind == ValueTypeKind::Known) =>
        {
            return key(
                D::Comparison,
                "ValueTypeKind.KNOWN",
                "between",
                &[
                    "ValueTypeKind.KNOWN",
                    "ValueTypeKind.KNOWN",
                    result,
                    "unknown",
                ],
                "expression",
            );
        }
        Expr::ConditionalExpr(_) => {
            return key(
                D::ScalarFunction,
                "ValueTypeKind.KNOWN",
                "conditional",
                &["Bool", "ValueTypeKind.KNOWN", "unknown"],
                "expression",
            );
        }
        Expr::MembershipExpr(id) => {
            let operation = if ast.get(id).negated { "not in" } else { "in" };
            return key(
                D::ScalarFunction,
                "ValueTypeKind.KNOWN",
                operation,
                &["Bool", "unknown"],
                "expression",
            );
        }
        Expr::CastExpr(id) => {
            let target = ast.get(ast.get(id).target).name.as_str();
            let [Some(source)] = operands[..] else {
                return Ok(None);
            };
            if !matches!(
                (source, target),
                ("Int", "Float" | "Text" | "Decimal") | ("Decimal", "Float" | "Decimal")
            ) || result != target
            {
                return Ok(None);
            }
            return key(
                D::Conversion,
                source,
                "cast",
                &[target, "unknown"],
                "expression",
            );
        }
        _ => {}
    }
    let Some(operands) = operands.into_iter().collect::<Option<Vec<&str>>>() else {
        return Ok(None);
    };
    if operands.is_empty() {
        return Ok(None);
    }
    match expr {
        Expr::UnaryExpr(id) if operands.len() == 1 => {
            return key(
                D::UnaryOperator,
                operands[0],
                &ast.get(id).operator,
                &[result, "preserve_operand"],
                "expression",
            );
        }
        Expr::BinaryExpr(id) if operands.len() == 2 => {
            return key(
                D::BinaryOperator,
                operands[0],
                &ast.get(id).operator,
                &[operands[1], result, "unknown"],
                "expression",
            );
        }
        _ => {}
    }
    if let Some(ProjectSQLExpression::ProjectSQLScalarCall(value)) =
        expressions.get(&demand.subject)
    {
        let symbol = &value.callee_symbol;
        if symbol.namespace == SymbolNamespace::Callable {
            return key(
                D::ScalarFunction,
                operands[0],
                &symbol.name,
                &call_operands(&operands, result),
                "expression",
            );
        }
    }
    if let Some(name) = _aggregate_argument_call(ast, demand) {
        return key(
            D::ScalarFunction,
            operands[0],
            name,
            &call_operands(&operands, result),
            "expression",
        );
    }
    Ok(None)
}

/// `expressions[reference]`.
fn _expression<'a>(
    expressions: &'a Expressions,
    reference: &Arc<ProjectSQLPlanRef>,
) -> Result<&'a ProjectSQLExpression, Raised> {
    // shortcut: KeyError's text would be the ref's dataclass repr; a verified plan holds every
    // argument ref, upgrade if an unverified caller appears.
    expressions
        .get(reference)
        .ok_or_else(|| Raised::new("KeyError", "ProjectSQLPlanRef"))
}

/// `source.fact.function` or `source.function_name`.
pub(super) fn _aggregate_function(source: &agg::Aggregate) -> &str {
    use pietto_project_core::py::ProjectAggregateResultFactOrProjectAggregateLeafFact as Fact;
    match source {
        agg::Aggregate::ProjectAggregateExpressionAnalysis(s) => match &s.fact {
            Fact::ProjectAggregateResultFact(f) => &f.function,
            Fact::ProjectAggregateLeafFact(f) => &f.function,
        },
        agg::Aggregate::ProjectJoinedAggregateOccurrence(s) => &s.function_name,
    }
}

/// Whether the one argument is a name the source reads as one direct field.
fn _direct_field(ast: &Ast, source: &agg::Aggregate, argument: &ProjectSQLExpression) -> bool {
    let node = argument.node();
    let names: Vec<&str> = match Expr::of(ast, node) {
        Some(Expr::NameExpr(id)) => vec![ast.get(id).name.as_str()],
        Some(Expr::DottedNameExpr(id)) => ast.get(id).parts.iter().map(String::as_str).collect(),
        _ => return false,
    };
    match source {
        // An expanded LET expression is not the direct-field proposition.
        agg::Aggregate::ProjectAggregateExpressionAnalysis(source) => {
            source.effective_argument.map(Expr::raw) == Some(node)
                && names.len() == 1
                && source.input_schema.fields.contains_key(names[0])
        }
        agg::Aggregate::ProjectJoinedAggregateOccurrence(source) => {
            source.field_dependencies.len() == 1 && source.field_dependencies[0].let_path.is_empty()
        }
    }
}

/// `aggregate_inputs`' result: the aggregate, function, arity, shape and argument type.
pub type AggregateInputs<'a> = (
    &'a Arc<agg::ProjectSQLAggregate>,
    &'a str,
    &'static str,
    &'static str,
    &'a str,
);

/// py: `_project/project_sql_plan_target_mapping.py:442`
/// Exact selected aggregate and direct input; complex shapes remain explicit.
pub fn aggregate_inputs<'a>(
    ast: &Ast,
    demand: &'a agg::ProjectSQLAggregateDemand,
    expressions: &'a Expressions,
) -> Result<Option<AggregateInputs<'a>>, Raised> {
    let agg::Witness::ProjectSQLAggregate(value) = &demand.witness else {
        return Ok(None);
    };
    let function = _aggregate_function(&value.source);
    if function == "string_agg" {
        if value.arguments.len() != 2 || value.order_by.is_empty() {
            return Ok(None);
        }
        let arguments = value
            .arguments
            .iter()
            .map(|reference| _expression(expressions, reference))
            .collect::<Result<Vec<_>, _>>()?;
        if arguments
            .iter()
            .any(|a| builtin_of(a.value_type()) != Some("Text"))
        {
            return Ok(None);
        }
        return Ok(Some((
            value,
            function,
            "2",
            "two_text_arguments_with_internal_order",
            "Text",
        )));
    }
    if value.arguments.is_empty() {
        return Ok(Some((value, function, "0", "no_argument", "NO_ARGUMENT")));
    }
    if value.arguments.len() != 1 {
        return Ok(None);
    }
    let argument = _expression(expressions, &value.arguments[0])?;
    if !_direct_field(ast, &value.source, argument) {
        return Ok(None);
    }
    Ok(builtin_of(argument.value_type()).map(|name| (value, function, "1", "direct_field", name)))
}

/// py: `_project/project_sql_plan_target_mapping.py:490`
pub fn _aggregate_key(
    ast: &Ast,
    demand: &agg::ProjectSQLAggregateDemand,
    expressions: &Expressions,
) -> Result<Option<Arc<CapabilityKey>>, Raised> {
    let Some((value, function, arity, shape, argument)) =
        aggregate_inputs(ast, demand, expressions)?
    else {
        return Ok(None);
    };
    let Some(result) = builtin_of(&value.value_type) else {
        return Ok(None);
    };
    key(
        D::Aggregate,
        function,
        "signature",
        &[
            arity,
            shape,
            argument,
            result,
            value.value_type.nullability.value(),
            "GROUP",
            "aggregate_result",
        ],
        "aggregate_signature",
    )
}

/// The name and operands of a closed window-function signature, `None` when
/// unmodeled (`_window_key` and `_valid_window_key` read the same table).
fn _window_signature(demand: &win::ProjectSQLWindowDemand) -> Option<(&str, Vec<&str>)> {
    let win::Witness::ProjectSQLWindow(value) = &demand.witness else {
        return None;
    };
    if !value.function.namespace.is_empty() {
        return None;
    }
    let name = value.function.name.as_str();
    let result = builtin_of(&value.value_type);
    let nullability = Some(value.value_type.nullability.value());
    let (head, order) = match name {
        "row_number" | "rank" | "dense_rank" | "percent_rank" | "cume_dist" => (
            [Some("0"), Some("no_argument"), result, nullability],
            "mandatory_local_order",
        ),
        "ntile" => (
            [Some("1"), Some("positive_int_literal"), result, nullability],
            "mandatory_local_order",
        ),
        "lag" | "lead" => (
            [
                Some("1..3"),
                Some("bounded_value_optional_offset_default"),
                Some("T"),
                Some("any_nullable_0_2_or_default_omitted_2"),
            ],
            "mandatory_local_order",
        ),
        "nth_value" => (
            [
                Some("2"),
                Some("bounded_value_positive_int_literal"),
                Some("T"),
                Some("nullable"),
            ],
            "mandatory_resolved_order",
        ),
        "first_value" | "last_value" => (
            [
                Some("1"),
                Some("bounded_value"),
                Some("T"),
                Some("nullable"),
            ],
            "mandatory_resolved_order",
        ),
        _ => return None,
    };
    let mut operands = head.into_iter().collect::<Option<Vec<_>>>()?;
    operands.extend(["WINDOW", "window_result", order]);
    Some((name, operands))
}

/// py: `_project/project_sql_plan_target_mapping.py:515`
pub fn _window_key(
    demand: &win::ProjectSQLWindowDemand,
) -> Result<Option<Arc<CapabilityKey>>, Raised> {
    match _window_signature(demand) {
        Some((name, operands)) => key(
            D::WindowFunction,
            name,
            "signature",
            &operands,
            "window_signature",
        ),
        None => Ok(None),
    }
}

/// `gap if key is None else None` for a keyed proposition.
fn unmodeled(key: &Option<Arc<CapabilityKey>>, gap: MappingGap) -> Option<Gap> {
    key.is_none().then_some(Gap::MappingGap(gap))
}

/// py: `_project/project_sql_plan_target_mapping.py:566`
pub fn build_propositions(
    ast: &Ast,
    entry: &ProjectSQLDemandEntry,
    expressions: &Expressions,
) -> Result<Vec<Arc<ProjectSQLTargetProposition>>, Raised> {
    use crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateDemandKind as A;
    use crate::_project::project_sql_plan_windows::ProjectSQLWindowDemandKind as W;
    use ProjectSQLDemandSubkind as X;
    if !_supported_entry(entry) {
        return Err(Raised::value_error(
            "Target mapping requires a supported original demand.",
        ));
    }
    let (demand, family) = (&entry.demand, entry.family);
    let mut items = Vec::new();
    let mut add = |kind, key, gap| {
        items.push(Arc::new(ProjectSQLTargetProposition {
            kind,
            witness: demand.clone(),
            key,
            gap,
        }));
    };
    if family == F::Source {
        add(K::SourceFamily, None, None);
    }
    if matches!(family, F::Export | F::StageValue | F::Literal)
        || (family == F::Window && entry.subkind == X::ProjectSQLWindowDemandKind(W::Argument))
    {
        let key = _type_key(type_evidence(demand))?;
        let gap = unmodeled(&key, MappingGap::TypeUnmodeled);
        add(K::Type, key, gap);
    }
    if let ProjectSQLDemand::ProjectSQLExpressionDemand(d) = demand {
        let key = _scalar_key(ast, d, expressions)?;
        let gap = unmodeled(&key, MappingGap::ScalarUnmodeled);
        add(K::Scalar, key, gap);
    }
    if family == F::Aggregate
        && entry.subkind == X::ProjectSQLAggregateDemandKind(A::AggregateOperation)
    {
        let key = match demand {
            ProjectSQLDemand::ProjectSQLAggregateDemand(d) => _aggregate_key(ast, d, expressions)?,
            _ => None,
        };
        let gap = unmodeled(&key, MappingGap::AggregateUnmodeled);
        add(K::Aggregate, key, gap);
    }
    if family == F::Window && entry.subkind == X::ProjectSQLWindowDemandKind(W::InputBagAndResult) {
        let key = match demand {
            ProjectSQLDemand::ProjectSQLWindowDemand(d) => _window_key(d)?,
            _ => None,
        };
        let gap = unmodeled(&key, MappingGap::WindowUnmodeled);
        add(K::Window, key, gap);
    }
    if let ProjectSQLDemand::ProjectSQLLiteralDemand(d) = demand {
        let key = _literal_key(&d.r#use.slot.value_type)?;
        let gap = unmodeled(&key, MappingGap::ScalarUnmodeled);
        add(K::Literal, key, gap);
        for requirement in LITERAL_GAPS {
            add(
                K::Residual,
                None,
                Some(Gap::ProjectSQLLiteralRequirement(requirement)),
            );
        }
    } else {
        let gap = residual(family).ok_or_else(_literal_residual_miss)?;
        add(K::Residual, None, Some(Gap::MappingGap(gap)));
    }
    Ok(items)
}

/// py: `_project/project_sql_plan_target_mapping.py:608`
pub fn _valid_type_key(key: Option<&CapabilityKey>, value: Option<TypeEvidence<'_>>) -> bool {
    let Some(resolved) = _resolved(value) else {
        return key.is_none();
    };
    if let Some(TypeEvidence::ValueType(v)) = value
        && v.kind != ValueTypeKind::Known
    {
        return key.is_none();
    }
    if let Some(name) = resolved.builtin() {
        return is_key(
            key,
            D::LogicalType,
            name,
            "catalog_membership",
            &[],
            "builtin_registry",
        );
    }
    match resolved.declaration() {
        None => key.is_none(),
        Some(subject) => is_key(
            key,
            D::LogicalType,
            subject,
            "declaration_kind",
            &[],
            "semantic_model",
        ),
    }
}

/// py: `_project/project_sql_plan_target_mapping.py:642`
pub fn _valid_literal_key(key: Option<&CapabilityKey>, value: &ValueType) -> bool {
    let Some((name, subject)) =
        builtin_of(value).and_then(|name| Some((name, literal_subject(name)?)))
    else {
        return key.is_none();
    };
    is_key(
        key,
        D::Literal,
        subject,
        "result",
        &[name, value.nullability.value()],
        "expression",
    )
}

/// py: `_project/project_sql_plan_target_mapping.py:657`
pub fn _valid_scalar_key(
    ast: &Ast,
    key: Option<&CapabilityKey>,
    demand: &ProjectSQLExpressionDemand,
    expressions: &Expressions,
) -> Result<bool, Raised> {
    let (expression, result) = (demand.expression, builtin_of(&demand.value_type));
    if !_known_expression(expression) {
        return Err(_unsupported(expression));
    }
    let values: Vec<Option<&str>> = demand.operand_types.iter().map(|v| builtin_of(v)).collect();
    if matches!(expression, Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_)) {
        return Ok(_valid_literal_key(key, &demand.value_type));
    }
    let Some(result) = result else {
        return Ok(key.is_none());
    };
    let expression_key = |domain, subject, operation, operands: &[&str]| {
        is_key(key, domain, subject, operation, operands, "expression")
    };
    match expression {
        Expr::ComparisonExpr(id) => {
            return Ok(expression_key(
                D::Comparison,
                "Expression",
                &ast.get(id).operator,
                &["Expression", result, "unknown"],
            ));
        }
        Expr::IsNullExpr(id) => {
            let operation = if ast.get(id).negated {
                "is not null"
            } else {
                "is null"
            };
            return Ok(expression_key(
                D::NullTest,
                "Expression",
                operation,
                &[result, "non_null"],
            ));
        }
        Expr::BetweenExpr(_)
            if demand
                .operand_types
                .iter()
                .all(|v| v.kind == ValueTypeKind::Known) =>
        {
            return Ok(expression_key(
                D::Comparison,
                "ValueTypeKind.KNOWN",
                "between",
                &[
                    "ValueTypeKind.KNOWN",
                    "ValueTypeKind.KNOWN",
                    result,
                    "unknown",
                ],
            ));
        }
        Expr::ConditionalExpr(_) => {
            return Ok(expression_key(
                D::ScalarFunction,
                "ValueTypeKind.KNOWN",
                "conditional",
                &["Bool", "ValueTypeKind.KNOWN", "unknown"],
            ));
        }
        Expr::MembershipExpr(id) => {
            let operation = if ast.get(id).negated { "not in" } else { "in" };
            return Ok(expression_key(
                D::ScalarFunction,
                "ValueTypeKind.KNOWN",
                operation,
                &["Bool", "unknown"],
            ));
        }
        Expr::CastExpr(id) => {
            // Unlike the builder, an unmodeled cast never validates (Python's conjunction).
            let target = ast.get(ast.get(id).target).name.as_str();
            let source = if values == [Some("Decimal")] {
                "Decimal"
            } else {
                "Int"
            };
            return Ok((target == "Float"
                || target == "Decimal"
                || source == "Int" && target == "Text")
                && values == [Some(source)]
                && result == target
                && expression_key(D::Conversion, source, "cast", &[target, "unknown"]));
        }
        _ => {}
    }
    let Some(values) = values.into_iter().collect::<Option<Vec<&str>>>() else {
        return Ok(key.is_none());
    };
    if values.is_empty() {
        return Ok(key.is_none());
    }
    match expression {
        Expr::UnaryExpr(id) if values.len() == 1 => {
            return Ok(expression_key(
                D::UnaryOperator,
                values[0],
                &ast.get(id).operator,
                &[result, "preserve_operand"],
            ));
        }
        Expr::BinaryExpr(id) if values.len() == 2 => {
            return Ok(expression_key(
                D::BinaryOperator,
                values[0],
                &ast.get(id).operator,
                &[values[1], result, "unknown"],
            ));
        }
        _ => {}
    }
    if let Some(ProjectSQLExpression::ProjectSQLScalarCall(value)) =
        expressions.get(&demand.subject)
    {
        // Unlike the builder, a non-callable symbol does not fall through.
        let symbol = &value.callee_symbol;
        return Ok(symbol.namespace == SymbolNamespace::Callable
            && expression_key(
                D::ScalarFunction,
                values[0],
                &symbol.name,
                &call_operands(&values, result),
            ));
    }
    if let Some(name) = _aggregate_argument_call(ast, demand) {
        return Ok(expression_key(
            D::ScalarFunction,
            values[0],
            name,
            &call_operands(&values, result),
        ));
    }
    Ok(key.is_none())
}

/// py: `_project/project_sql_plan_target_mapping.py:776`
pub fn _valid_window_key(
    key: Option<&CapabilityKey>,
    demand: &win::ProjectSQLWindowDemand,
) -> bool {
    match _window_signature(demand) {
        Some((name, operands)) => is_key(
            key,
            D::WindowFunction,
            name,
            "signature",
            &operands,
            "window_signature",
        ),
        None => key.is_none(),
    }
}

/// py: `_project/project_sql_plan_target_mapping.py:826`
pub fn _valid_aggregate_key(
    ast: &Ast,
    key: Option<&CapabilityKey>,
    demand: &agg::ProjectSQLAggregateDemand,
    expressions: &Expressions,
) -> Result<bool, Raised> {
    let agg::Witness::ProjectSQLAggregate(value) = &demand.witness else {
        return Ok(key.is_none());
    };
    let name = _aggregate_function(&value.source);
    let signature = |operands: &[&str]| {
        is_key(
            key,
            D::Aggregate,
            name,
            "signature",
            operands,
            "aggregate_signature",
        )
    };
    if name == "string_agg" {
        if key.is_none() || value.arguments.len() != 2 || value.order_by.is_empty() {
            return Ok(false);
        }
        for reference in &value.arguments {
            if builtin_of(_expression(expressions, reference)?.value_type()) != Some("Text") {
                return Ok(false);
            }
        }
        return Ok(builtin_of(&value.value_type) == Some("Text")
            && value.value_type.nullability.value() == "nullable"
            && signature(&[
                "2",
                "two_text_arguments_with_internal_order",
                "Text",
                "Text",
                "nullable",
                "GROUP",
                "aggregate_result",
            ]));
    }
    let (mut arity, mut shape, mut argument_type) = ("0", "no_argument", "NO_ARGUMENT");
    if !value.arguments.is_empty() {
        if value.arguments.len() != 1 {
            return Ok(key.is_none());
        }
        let argument = _expression(expressions, &value.arguments[0])?;
        if !_direct_field(ast, &value.source, argument) {
            return Ok(key.is_none());
        }
        let Some(name) = builtin_of(argument.value_type()) else {
            return Ok(key.is_none());
        };
        (arity, shape, argument_type) = ("1", "direct_field", name);
    }
    let Some(result_type) = builtin_of(&value.value_type) else {
        return Ok(key.is_none());
    };
    Ok(signature(&[
        arity,
        shape,
        argument_type,
        result_type,
        value.value_type.nullability.value(),
        "GROUP",
        "aggregate_result",
    ]))
}

/// py: `_project/project_sql_plan_target_mapping.py:911`
/// Check supplied rows, independently of the mapping classifier/builders.
/// The class checks on the rows and key fields are the Rust types.
pub fn check_propositions(
    ast: &Ast,
    entry: &ProjectSQLDemandEntry,
    propositions: &[Arc<ProjectSQLTargetProposition>],
    expressions: &Expressions,
) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateDemandKind as A;
    use crate::_project::project_sql_plan_windows::ProjectSQLWindowDemandKind as W;
    use ProjectSQLDemand as Dm;
    if !_supported_entry(entry) {
        return Ok(false);
    }
    let (demand, family) = (&entry.demand, entry.family);
    let mut expected = Vec::new();
    if matches!(demand, Dm::ProjectSQLSourceRealizationDemand(_)) {
        expected.push(K::SourceFamily);
    }
    if matches!(
        demand,
        Dm::ProjectSQLExportRepresentationDemand(_)
            | Dm::ProjectSQLStageValueDemand(_)
            | Dm::ProjectSQLLiteralDemand(_)
    ) {
        expected.push(K::Type);
    }
    if matches!(demand, Dm::ProjectSQLExpressionDemand(_)) {
        expected.push(K::Scalar);
    }
    if let Dm::ProjectSQLAggregateDemand(d) = demand
        && d.kind == A::AggregateOperation
    {
        expected.push(K::Aggregate);
    }
    if let Dm::ProjectSQLWindowDemand(d) = demand {
        if d.kind == W::InputBagAndResult {
            expected.push(K::Window);
        }
        if d.kind == W::Argument {
            expected.push(K::Type);
        }
    }
    if matches!(demand, Dm::ProjectSQLLiteralDemand(_)) {
        expected.push(K::Literal);
        expected.extend([K::Residual; 5]);
    } else {
        if residual(family).is_none() {
            return Ok(false);
        }
        expected.push(K::Residual);
    }
    if propositions.len() != expected.len() {
        return Ok(false);
    }
    let mut residual_position = 0;
    for (value, &kind) in propositions.iter().zip(&expected) {
        if value.kind != kind || value.witness != *demand {
            return Ok(false);
        }
        let key = value.key.as_deref();
        if key.is_some_and(|k| k.dialect.is_some() || k.extension.is_some()) {
            return Ok(false);
        }
        if kind == K::Residual {
            let gap = if family == F::Literal {
                Gap::ProjectSQLLiteralRequirement(LITERAL_GAPS[residual_position])
            } else {
                Gap::MappingGap(residual(family).ok_or_else(_literal_residual_miss)?)
            };
            residual_position += 1;
            if key.is_some() || value.gap != Some(gap) {
                return Ok(false);
            }
            continue;
        }
        if kind == K::SourceFamily {
            if key.is_some() || value.gap.is_some() {
                return Ok(false);
            }
            continue;
        }
        let gap = match kind {
            K::Type => Some(MappingGap::TypeUnmodeled),
            K::Scalar | K::Literal => Some(MappingGap::ScalarUnmodeled),
            K::Aggregate => Some(MappingGap::AggregateUnmodeled),
            K::Window => Some(MappingGap::WindowUnmodeled),
            _ => None,
        };
        if value.gap != gap.filter(|_| key.is_none()).map(Gap::MappingGap) {
            return Ok(false);
        }
        let valid = match (kind, demand) {
            (K::Type, _) => _valid_type_key(key, type_evidence(demand)),
            (K::Scalar, Dm::ProjectSQLExpressionDemand(d)) => {
                _valid_scalar_key(ast, key, d, expressions)?
            }
            (K::Literal, Dm::ProjectSQLLiteralDemand(d)) => {
                _valid_literal_key(key, &d.r#use.slot.value_type)
            }
            (K::Window, Dm::ProjectSQLWindowDemand(d)) => _valid_window_key(key, d),
            (K::Aggregate, Dm::ProjectSQLAggregateDemand(d)) => {
                _valid_aggregate_key(ast, key, d, expressions)?
            }
            // Each kind is expected only for its own demand class.
            _ => false,
        };
        if !valid {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pietto_semantic::semantic::model::EffectiveNullability;

    fn value(name: &str, kind: TypeKind, known: bool) -> ValueType {
        ValueType {
            resolved_type: Arc::new(ResolvedType {
                name: name.to_owned(),
                kind,
                definition: None,
            }),
            nullability: EffectiveNullability::Nullable,
            kind: if known {
                ValueTypeKind::Known
            } else {
                ValueTypeKind::Unknown
            },
            digits: Default::default(),
        }
    }

    #[test]
    fn type_and_literal_keys_validate() {
        let cases = [
            value("Int", TypeKind::Builtin, true),
            value("Date", TypeKind::Builtin, true),
            value("Money", TypeKind::TypeAlias, true),
            value("Color", TypeKind::Enum, true),
            value("Int", TypeKind::Builtin, false),
            value("?", TypeKind::Unknown, true),
        ];
        for case in &cases {
            let evidence = Some(TypeEvidence::ValueType(case));
            let key = _type_key(evidence).unwrap();
            assert!(
                _valid_type_key(key.as_deref(), evidence),
                "{}",
                case.resolved_type.name
            );
            let literal = _literal_key(case).unwrap();
            assert!(_valid_literal_key(literal.as_deref(), case));
        }
        let key = _type_key(Some(TypeEvidence::ValueType(&cases[0])))
            .unwrap()
            .unwrap();
        assert_eq!(
            (
                key.subject.as_deref(),
                key.operation.as_deref(),
                key.context.as_deref()
            ),
            (
                Some("Int"),
                Some("catalog_membership"),
                Some("builtin_registry")
            )
        );
        let literal = _literal_key(&cases[0]).unwrap().unwrap();
        assert_eq!(literal.operands, ["Int", "nullable"]);
        assert!(_literal_key(&cases[1]).unwrap().is_none());
        assert!(
            _type_key(Some(TypeEvidence::ValueType(&cases[4])))
                .unwrap()
                .is_none()
        );
        assert!(!_valid_type_key(
            Some(&key),
            Some(TypeEvidence::ValueType(&cases[2]))
        ));
        assert!(_type_key(None).unwrap().is_none() && _valid_type_key(None, None));
    }
}
