//! Mirror of `pietto._project.project_sql_plan_expressions` (`src/pietto/_project/project_sql_plan_expressions.py`, 1049 lines; Pietto 191f0eed).
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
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

use pietto_ast::ast_nodes::{Ast, Expr, Id, ParameterRefExpr};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_semantic::semantic::model::EffectiveNullability;

use crate::_project::project_sql_plan::{ProjectSQLPlanRef, Raised};
use crate::_project::project_sql_plan_aggregation::{
    ProjectSQLAggregateArgumentCall, ProjectSQLResultReference,
};
use crate::_project::project_sql_plan_windows::ProjectSQLWindowReference;

/// py: `_project/project_sql_plan_expressions.py:92`
pub const _KNOWN_EXPRESSIONS: &[pietto_ast::ast_nodes::NodeKind] = {
    use pietto_ast::ast_nodes::NodeKind as K;
    &[
        K::LiteralExpr,
        K::NameExpr,
        K::DottedNameExpr,
        K::CallExpr,
        K::UnaryExpr,
        K::ConditionalExpr,
        K::MembershipExpr,
        K::RelationExistsExpr,
        K::AnyExpr,
        K::RelationScalarExpr,
        K::RelationMembershipExpr,
        K::CastExpr,
        K::BinaryExpr,
        K::ComparisonExpr,
        K::BetweenExpr,
        K::IsNullExpr,
        K::WindowExpr,
        K::ParameterRefExpr,
        K::CapturedFieldExpr,
    ]
};

/// py: `_project/project_sql_plan_expressions.py:117`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectSQLOrdinaryEvidence {
    ProjectModuleLetBindingFact(Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleLetBindingFact>),
    ProjectModuleSelectExpressionFact(Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectExpressionFact>),
    ProjectModuleWhereFact(Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWhereFact>),
    ProjectNoJoinScalarExpression(Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinScalarExpression>),
}

/// py: `_project/project_sql_plan_expressions.py:123`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectSQLScalarEvidence {
    ProjectSQLOrdinaryEvidence(ProjectSQLOrdinaryEvidence),
    ProjectModuleNestedCarryFact(Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact>),
    ProjectJoinedLetValue(Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetValue>),
    ProjectConcreteJoinedNamespaceExpression(Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>),
    ProjectJoinCondition(Arc<pietto_project_core::_project::project_join_conditions::ProjectJoinCondition>),
    Evidence(crate::_project::project_sql_plan_aggregation::Evidence),
    Qualify(crate::_project::project_sql_plan_windows::Qualify),
}

pietto_project_core::project_str_enum! {
    /// py: `_project/project_sql_plan_expressions.py:134`
    ProjectSQLExpressionRole {
        /// `MATCH`
        Match = "match",
        /// `LET`
        Let = "let",
        /// `WHERE`
        Where = "where",
        /// `SELECT`
        Select = "select",
        /// `AGGREGATE_ARGUMENT`
        AggregateArgument = "aggregate_argument",
        /// `SATISFYING`
        Satisfying = "satisfying",
        /// `QUALIFY`
        Qualify = "qualify",
        /// `ORDER`: a computed ORDER BY key, a hidden value of its relation's projection.
        Order = "order",
    }
}

pietto_project_core::project_str_enum! {
    /// py: `_project/project_sql_plan_expressions.py:144`
    ProjectSQLStageKind {
        /// `LET`
        Let = "let",
        /// `WHERE`
        Where = "where",
        /// `PROJECTION`
        Projection = "projection",
        /// `AGGREGATE`
        Aggregate = "aggregate",
        /// `SATISFYING`
        Satisfying = "satisfying",
        /// `WINDOW`
        Window = "window",
        /// `QUALIFY`
        Qualify = "qualify",
    }
}

pietto_project_core::project_str_enum! {
    /// py: `_project/project_sql_plan_expressions.py:154`
    ProjectSQLStagePortKind {
        /// `INPUT`
        Input = "input",
        /// `EXPORT`
        Export = "export",
    }
}

/// py: `_project/project_sql_plan_expressions.py:160`
pub struct ProjectSQLExpressionSite {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub block: Arc<ProjectSQLPlanRef>,
    pub role: ProjectSQLExpressionRole,
    pub ordinal: i64,
    pub occurrence: crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem,
    pub input_schema: Arc<pietto_project_core::_project::model::ProjectRowSchema>,
    pub let_scope: Arc<pietto_project_core::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub let_prefix: Vec<Id<pietto_ast::ast_nodes::LetBinding>>,
    pub evidence: ProjectSQLScalarEvidence,
    pub references: Vec<Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>,
}
pyvalue::identity_eq!(ProjectSQLExpressionSite);

/// py: `_project/project_sql_plan_expressions.py:175`
pub struct ProjectSQLJoinedSite {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub block: Arc<ProjectSQLPlanRef>,
    pub role: ProjectSQLExpressionRole,
    pub ordinal: i64,
    pub occurrence: crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem,
    pub namespace: Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace>,
    pub evidence: crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155,
    pub references: Vec<crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29>,
}
pyvalue::identity_eq!(ProjectSQLJoinedSite);

/// py: `_project/project_sql_plan_expressions.py:195`
pub struct ProjectSQLMatchSite {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub block: Arc<ProjectSQLPlanRef>,
    pub role: ProjectSQLExpressionRole,
    pub ordinal: i64,
    pub occurrence: Id<pietto_ast::ast_nodes::JoinOnClause>,
    pub evidence: Arc<pietto_project_core::_project::project_join_conditions::ProjectJoinCondition>,
    pub references: Vec<
        Arc<pietto_project_core::_project::project_join_conditions::ProjectJoinConditionReference>,
    >,
}
pyvalue::identity_eq!(ProjectSQLMatchSite);

/// py: `_project/project_sql_plan_expressions.py:206`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLSite {
    ProjectSQLExpressionSite(Arc<ProjectSQLExpressionSite>),
    ProjectSQLJoinedSite(Arc<ProjectSQLJoinedSite>),
    ProjectSQLMatchSite(Arc<ProjectSQLMatchSite>),
    ProjectSQLAggregateSite(
        Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateSite>,
    ),
    ProjectSQLQualifySite(Arc<crate::_project::project_sql_plan_windows::ProjectSQLQualifySite>),
}

impl ProjectSQLSite {
    /// `site.ref`.
    pub fn r#ref(&self) -> &Arc<ProjectSQLPlanRef> {
        match self {
            Self::ProjectSQLExpressionSite(v) => &v.r#ref,
            Self::ProjectSQLJoinedSite(v) => &v.r#ref,
            Self::ProjectSQLMatchSite(v) => &v.r#ref,
            Self::ProjectSQLAggregateSite(v) => &v.r#ref,
            Self::ProjectSQLQualifySite(v) => &v.r#ref,
        }
    }
    /// `site.block`.
    pub fn block(&self) -> &Arc<ProjectSQLPlanRef> {
        match self {
            Self::ProjectSQLExpressionSite(v) => &v.block,
            Self::ProjectSQLJoinedSite(v) => &v.block,
            Self::ProjectSQLMatchSite(v) => &v.block,
            Self::ProjectSQLAggregateSite(v) => &v.block,
            Self::ProjectSQLQualifySite(v) => &v.block,
        }
    }
    /// `site.owner`.
    pub fn owner(&self) -> &Arc<ProjectDeclarationOccurrence> {
        match self {
            Self::ProjectSQLExpressionSite(v) => &v.owner,
            Self::ProjectSQLJoinedSite(v) => &v.owner,
            Self::ProjectSQLMatchSite(v) => &v.owner,
            Self::ProjectSQLAggregateSite(v) => &v.owner,
            Self::ProjectSQLQualifySite(v) => &v.owner,
        }
    }
    /// `site.evidence`, as the scalar-evidence union every site kind's evidence belongs to.
    pub fn evidence(&self) -> ProjectSQLScalarEvidence {
        use crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155 as J;
        use ProjectSQLScalarEvidence as E;
        match self {
            Self::ProjectSQLExpressionSite(site) => site.evidence.clone(),
            Self::ProjectSQLJoinedSite(site) => match &site.evidence {
                J::ProjectJoinedLetValue(value) => E::ProjectJoinedLetValue(value.clone()),
                J::ProjectConcreteJoinedNamespaceExpression(value) => {
                    E::ProjectConcreteJoinedNamespaceExpression(value.clone())
                }
                J::ProjectModuleNestedCarryFact(fact) => {
                    E::ProjectModuleNestedCarryFact(fact.clone())
                }
            },
            Self::ProjectSQLMatchSite(site) => E::ProjectJoinCondition(site.evidence.clone()),
            Self::ProjectSQLAggregateSite(site) => E::Evidence(site.evidence.clone()),
            Self::ProjectSQLQualifySite(site) => E::Qualify(site.evidence.clone()),
        }
    }
    /// `site.role`.
    pub fn role(&self) -> ProjectSQLExpressionRole {
        match self {
            Self::ProjectSQLExpressionSite(v) => v.role,
            Self::ProjectSQLJoinedSite(v) => v.role,
            Self::ProjectSQLMatchSite(v) => v.role,
            Self::ProjectSQLAggregateSite(v) => v.role,
            Self::ProjectSQLQualifySite(v) => v.role,
        }
    }
}

/// py: `_project/project_sql_plan_expressions.py:223`
pub struct ProjectSQLLiteral {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::LiteralExpr>,
}
pyvalue::identity_eq!(ProjectSQLLiteral);

/// py: `_project/project_sql_plan_expressions.py:228`
pub struct ProjectSQLBoundLiteral {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::LiteralExpr>,
    pub r#use: Arc<crate::_project::project_sql_plan_literals::ProjectSQLBindUse>,
}
pyvalue::identity_eq!(ProjectSQLBoundLiteral);

/// py: `_project/project_sql_plan_expressions.py:234`
#[derive(Debug)]
pub struct ProjectSQLQueryParameter {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub ordinal: i64,
    pub declaration: Id<pietto_ast::ast_nodes::QueryParameter>,
    pub tag: String,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub decimal: Option<(i64, i64)>,
}
pyvalue::identity_eq!(ProjectSQLQueryParameter);

/// The entry query's header parameter that `read` names, by position and name.
pub fn read_parameter(
    ast: &Ast,
    parameters: &[Arc<ProjectSQLQueryParameter>],
    read: Id<ParameterRefExpr>,
) -> Result<Arc<ProjectSQLQueryParameter>, Raised> {
    let read = ast.get(read);
    usize::try_from(read.ordinal)
        .ok()
        .and_then(|ordinal| parameters.get(ordinal))
        .filter(|parameter| ast.get(parameter.declaration).name == read.name)
        .cloned()
        .ok_or_else(|| Raised::value_error("Parameter read is outside its entry query."))
}

/// A header parameter that gives a LIMIT or a frame offset, which no row expression holds. Its
/// `ref` is the limit's or the window policy's.
pub struct ProjectSQLCountRead {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub expression: Id<ParameterRefExpr>,
    pub parameter: Arc<ProjectSQLQueryParameter>,
}
pyvalue::identity_eq!(ProjectSQLCountRead);
impl ProjectSQLCountRead {
    /// The read of `expression`, None for a static count.
    pub fn of(
        ast: &Ast,
        parameters: &[Arc<ProjectSQLQueryParameter>],
        r#ref: &Arc<ProjectSQLPlanRef>,
        owner: &Arc<ProjectDeclarationOccurrence>,
        expression: Expr,
    ) -> Result<Option<Arc<Self>>, Raised> {
        let Expr::ParameterRefExpr(expression) = expression else {
            return Ok(None);
        };
        Ok(Some(Arc::new(Self {
            r#ref: r#ref.clone(),
            owner: owner.clone(),
            expression,
            parameter: read_parameter(ast, parameters, expression)?,
        })))
    }

    /// Whether this is the read of `expression` in the count that `ref` names.
    pub fn verified(
        &self,
        ast: &Ast,
        parameters: &[Arc<ProjectSQLQueryParameter>],
        r#ref: &Arc<ProjectSQLPlanRef>,
        owner: &Arc<ProjectDeclarationOccurrence>,
        expression: Expr,
    ) -> bool {
        Arc::ptr_eq(&self.r#ref, r#ref)
            && Arc::ptr_eq(&self.owner, owner)
            && Expr::ParameterRefExpr(self.expression) == expression
            && read_parameter(ast, parameters, self.expression)
                .is_ok_and(|parameter| Arc::ptr_eq(&parameter, &self.parameter))
            && self.parameter.tag == "Int"
            && self.parameter.value_type.nullability == EffectiveNullability::NonNull
    }
}

/// py: `_project/project_sql_plan_expressions.py:247`
pub struct ProjectSQLParameterRead {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<ParameterRefExpr>,
    pub parameter: Arc<ProjectSQLQueryParameter>,
}
pyvalue::identity_eq!(ProjectSQLParameterRead);

/// py: `_project/project_sql_plan_expressions.py:255`
pub struct ProjectSQLReference {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub reference: Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>,
    pub port: Arc<ProjectSQLPlanRef>,
    pub symbol: Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
}
pyvalue::identity_eq!(ProjectSQLReference);

/// py: `_project/project_sql_plan_expressions.py:263`
pub struct ProjectSQLJoinedReference {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub reference: pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution,
    pub port: Arc<ProjectSQLPlanRef>,
    pub symbol: Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
}
pyvalue::identity_eq!(ProjectSQLJoinedReference);

/// py: `_project/project_sql_plan_expressions.py:271`
pub struct ProjectSQLMatchReference {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub reference:
        Arc<pietto_project_core::_project::project_join_conditions::ProjectJoinConditionReference>,
    pub port: Arc<ProjectSQLPlanRef>,
    pub symbol: Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
}
pyvalue::identity_eq!(ProjectSQLMatchReference);

/// py: `_project/project_sql_plan_expressions.py:279`
pub struct ProjectSQLUnary {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::UnaryExpr>,
    pub operand: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLUnary);

/// py: `_project/project_sql_plan_expressions.py:285`
pub struct ProjectSQLBinary {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::BinaryExpr>,
    pub left: Arc<ProjectSQLPlanRef>,
    pub right: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLBinary);

/// py: `_project/project_sql_plan_expressions.py:292`
pub struct ProjectSQLComparison {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::ComparisonExpr>,
    pub left: Arc<ProjectSQLPlanRef>,
    pub right: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLComparison);

/// py: `_project/project_sql_plan_expressions.py:299`
pub struct ProjectSQLIsNull {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::IsNullExpr>,
    pub value: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLIsNull);

/// py: `_project/project_sql_plan_expressions.py:305`
pub struct ProjectSQLBetween {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::BetweenExpr>,
    pub value: Arc<ProjectSQLPlanRef>,
    pub lower: Arc<ProjectSQLPlanRef>,
    pub upper: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLBetween);

/// py: `_project/project_sql_plan_expressions.py:313`
pub struct ProjectSQLConditional {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::ConditionalExpr>,
    pub when_true: Arc<ProjectSQLPlanRef>,
    pub condition: Arc<ProjectSQLPlanRef>,
    pub when_false: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLConditional);

/// py: `_project/project_sql_plan_expressions.py:321`
pub struct ProjectSQLMembership {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::MembershipExpr>,
    pub value: Arc<ProjectSQLPlanRef>,
    pub options: Vec<Arc<ProjectSQLPlanRef>>,
}
pyvalue::identity_eq!(ProjectSQLMembership);

/// py: `_project/project_sql_plan_expressions.py:328`
pub struct ProjectSQLAny {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::AnyExpr>,
    pub r#use: Arc<ProjectSQLPlanRef>,
    pub predicate: Arc<ProjectSQLPlanRef>,
    pub evidence: Arc<pietto_project_core::_project::existence_values::ProjectAnyValue>,
}
pyvalue::identity_eq!(ProjectSQLAny);

/// py: `_project/project_sql_plan_expressions.py:338`
pub struct ProjectSQLAnyReference {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub reference: Arc<pietto_project_core::_project::existence_values::ProjectAnyReference>,
    pub r#use: Option<Arc<ProjectSQLPlanRef>>,
    pub position: Option<i64>,
    pub port: Option<Arc<ProjectSQLPlanRef>>,
}
pyvalue::identity_eq!(ProjectSQLAnyReference);
impl ProjectSQLAnyReference {
    /// py: line 347
    pub fn __post_init__(&self) -> Result<(), crate::_project::project_sql_plan::Raised> {
        use crate::_project::project_sql_plan::Raised;
        use crate::py::NameExprOrDottedNameExpr as P;
        use pietto_project_core::py::NameExprOrDottedNameExpr as C;
        let local = self.r#use.is_some() && self.position.is_some_and(|p| p >= 0);
        let same_expression = match (&self.reference.expression, &self.expression) {
            (C::NameExpr(a), P::NameExpr(b)) => a == b,
            (C::DottedNameExpr(a), P::DottedNameExpr(b)) => a == b,
            _ => false,
        };
        if !same_expression || self.reference.target().is_none() {
            return Err(Raised::value_error(
                "ANY reference requires its unique checked occurrence.",
            ));
        }
        if !((local && self.port.is_none())
            || (self.r#use.is_none() && self.position.is_none() && self.port.is_some()))
        {
            return Err(Raised::value_error(
                "ANY reference requires exactly one lexical input or outer port.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_sql_plan_expressions.py:366`
pub struct ProjectSQLRelationExists {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::RelationExistsExpr>,
    pub r#use: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLRelationExists);

/// py: `_project/project_sql_plan_expressions.py:374`
pub struct ProjectSQLRelationScalar {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::RelationScalarExpr>,
    pub r#use: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLRelationScalar);

/// py: `_project/project_sql_plan_expressions.py:382`
pub struct ProjectSQLRelationMembership {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::RelationMembershipExpr>,
    pub value: Arc<ProjectSQLPlanRef>,
    pub r#use: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLRelationMembership);

/// py: `_project/project_sql_plan_expressions.py:392`
pub struct ProjectSQLCapturedField {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::CapturedFieldExpr>,
    pub capture: Arc<ProjectSQLPlanRef>,
    pub position: i64,
}
pyvalue::identity_eq!(ProjectSQLCapturedField);

/// py: `_project/project_sql_plan_expressions.py:405`
pub struct ProjectSQLCast {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::CastExpr>,
    pub value: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLCast);

/// py: `_project/project_sql_plan_expressions.py:411`
pub struct ProjectSQLScalarCall {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::CallExpr>,
    pub callee_symbol: Arc<pietto_ir::ir::model::SymbolId>,
    pub arguments: Vec<Arc<ProjectSQLPlanRef>>,
}
pyvalue::identity_eq!(ProjectSQLScalarCall);

/// py: `_project/project_sql_plan_expressions.py:418`
pub struct ProjectSQLListOperation {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::CallExpr>,
    pub reference: Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>,
    pub port: Arc<ProjectSQLPlanRef>,
    pub symbol: Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
    pub operation: String,
    pub body: Option<Arc<ProjectSQLPlanRef>>,
    pub condition: Option<Arc<ProjectSQLPlanRef>>,
}
pyvalue::identity_eq!(ProjectSQLListOperation);

/// py: `_project/project_sql_plan_expressions.py:436`
pub struct ProjectSQLElementReference {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Id<pietto_ast::ast_nodes::DottedNameExpr>,
    pub operation: Arc<ProjectSQLPlanRef>,
    pub position: i64,
}
pyvalue::identity_eq!(ProjectSQLElementReference);

// The two unions share their base variants, in order. Only the stage
// expressions need to lift a narrower site into the general site union.
macro_rules! expression_unions {
    (base { $($base:ident),+ $(,)? } stages { $($stage:ident => $site:ident),+ $(,)? }) => {
        /// py: `_project/project_sql_plan_expressions.py:216`
        #[derive(Clone, PartialEq, Eq, Hash)]
        pub enum ProjectSQLExpressionBase {
            $($base(Arc<$base>),)+
        }

        /// py: `_project/project_sql_plan_expressions.py:446`
        #[derive(Clone, PartialEq, Eq, Hash)]
        pub enum ProjectSQLExpression {
            $($base(Arc<$base>),)+
            $($stage(Arc<$stage>),)+
        }

        impl ProjectSQLExpression {
            pub fn r#ref(&self) -> &Arc<ProjectSQLPlanRef> {
                match self {
                    $(Self::$base(value) => &value.r#ref,)+
                    $(Self::$stage(value) => &value.r#ref,)+
                }
            }

            pub fn site(&self) -> ProjectSQLSite {
                match self {
                    $(Self::$base(value) => value.site.clone(),)+
                    $(Self::$stage(value) => ProjectSQLSite::$site(value.site.clone()),)+
                }
            }

            pub fn value_type(&self) -> &Arc<pietto_semantic::semantic::model::ValueType> {
                match self {
                    $(Self::$base(value) => &value.value_type,)+
                    $(Self::$stage(value) => &value.value_type,)+
                }
            }
        }
    };
}

expression_unions! {
    base {
        ProjectSQLLiteral, ProjectSQLBoundLiteral, ProjectSQLParameterRead,
        ProjectSQLReference, ProjectSQLJoinedReference, ProjectSQLMatchReference,
        ProjectSQLUnary, ProjectSQLBinary, ProjectSQLComparison,
        ProjectSQLIsNull, ProjectSQLBetween, ProjectSQLConditional,
        ProjectSQLMembership, ProjectSQLAny, ProjectSQLAnyReference,
        ProjectSQLRelationExists, ProjectSQLRelationScalar, ProjectSQLRelationMembership,
        ProjectSQLCapturedField, ProjectSQLCast, ProjectSQLScalarCall,
        ProjectSQLListOperation, ProjectSQLElementReference,
    }
    stages {
        ProjectSQLResultReference => ProjectSQLAggregateSite,
        ProjectSQLWindowReference => ProjectSQLQualifySite,
        ProjectSQLAggregateArgumentCall => ProjectSQLAggregateSite,
    }
}

impl ProjectSQLExpression {
    /// `expression.expression`: the AST node this plan value stands for.
    pub fn expression(&self) -> Expr {
        use crate::py::NameExprOrDottedNameExpr as N;
        use pietto_ast::ast_nodes::Expr as E;
        match self {
            Self::ProjectSQLLiteral(v) => E::LiteralExpr(v.expression),
            Self::ProjectSQLBoundLiteral(v) => E::LiteralExpr(v.expression),
            Self::ProjectSQLParameterRead(v) => E::ParameterRefExpr(v.expression),
            Self::ProjectSQLReference(v) => match v.expression {
                N::NameExpr(id) => E::NameExpr(id),
                N::DottedNameExpr(id) => E::DottedNameExpr(id),
            },
            Self::ProjectSQLJoinedReference(v) => match v.expression {
                N::NameExpr(id) => E::NameExpr(id),
                N::DottedNameExpr(id) => E::DottedNameExpr(id),
            },
            Self::ProjectSQLMatchReference(v) => match v.expression {
                N::NameExpr(id) => E::NameExpr(id),
                N::DottedNameExpr(id) => E::DottedNameExpr(id),
            },
            Self::ProjectSQLUnary(v) => E::UnaryExpr(v.expression),
            Self::ProjectSQLBinary(v) => E::BinaryExpr(v.expression),
            Self::ProjectSQLComparison(v) => E::ComparisonExpr(v.expression),
            Self::ProjectSQLIsNull(v) => E::IsNullExpr(v.expression),
            Self::ProjectSQLBetween(v) => E::BetweenExpr(v.expression),
            Self::ProjectSQLConditional(v) => E::ConditionalExpr(v.expression),
            Self::ProjectSQLMembership(v) => E::MembershipExpr(v.expression),
            Self::ProjectSQLAny(v) => E::AnyExpr(v.expression),
            Self::ProjectSQLAnyReference(v) => match v.expression {
                N::NameExpr(id) => E::NameExpr(id),
                N::DottedNameExpr(id) => E::DottedNameExpr(id),
            },
            Self::ProjectSQLRelationExists(v) => E::RelationExistsExpr(v.expression),
            Self::ProjectSQLRelationScalar(v) => E::RelationScalarExpr(v.expression),
            Self::ProjectSQLRelationMembership(v) => E::RelationMembershipExpr(v.expression),
            Self::ProjectSQLCapturedField(v) => E::CapturedFieldExpr(v.expression),
            Self::ProjectSQLCast(v) => E::CastExpr(v.expression),
            Self::ProjectSQLScalarCall(v) => E::CallExpr(v.expression),
            Self::ProjectSQLListOperation(v) => E::CallExpr(v.expression),
            Self::ProjectSQLElementReference(v) => E::DottedNameExpr(v.expression),
            Self::ProjectSQLResultReference(v) => v.expression,
            Self::ProjectSQLWindowReference(v) => v.expression,
            Self::ProjectSQLAggregateArgumentCall(v) => E::CallExpr(v.expression),
        }
    }
    /// `id(expression.expression)`.
    pub fn node(&self) -> pietto_ast::ast_nodes::NodeId {
        self.expression().raw()
    }
    /// `getattr(expression, "port", None)`.
    pub fn port(&self) -> Option<&Arc<ProjectSQLPlanRef>> {
        match self {
            Self::ProjectSQLReference(v) => Some(&v.port),
            Self::ProjectSQLJoinedReference(v) => Some(&v.port),
            Self::ProjectSQLMatchReference(v) => Some(&v.port),
            Self::ProjectSQLAnyReference(v) => v.port.as_ref(),
            Self::ProjectSQLListOperation(v) => Some(&v.port),
            Self::ProjectSQLResultReference(v) => Some(&v.port),
            Self::ProjectSQLWindowReference(v) => Some(&v.port),
            _ => None,
        }
    }
}

/// py: `_project/project_sql_plan_expressions.py:477`
pub struct ProjectSQLExpressionOperand {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub parent: Arc<ProjectSQLPlanRef>,
    pub position: i64,
    pub child: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLExpressionOperand);

/// py: `_project/project_sql_plan_expressions.py:486`
pub struct ProjectSQLStagePort {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub block: Arc<ProjectSQLPlanRef>,
    pub kind: ProjectSQLStagePortKind,
    pub key: crate::py::ProjectRowFieldOrLetBindingEtc4210bf,
    pub source: Arc<ProjectSQLPlanRef>,
    pub type_evidence: crate::py::ProjectRowFieldOrValueType,
}
pyvalue::identity_eq!(ProjectSQLStagePort);

/// py: `_project/project_sql_plan_expressions.py:505`
pub struct ProjectSQLStageContext {
    pub block: Arc<ProjectSQLPlanRef>,
    pub ports: Vec<Arc<ProjectSQLStagePort>>,
    pub symbols: Vec<Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>>,
    pub _ports: indexmap::IndexMap<Arc<ProjectSQLPlanRef>, Arc<ProjectSQLStagePort>>,
    pub _symbols: indexmap::IndexMap<
        Arc<ProjectSQLPlanRef>,
        Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
    >,
}
pyvalue::identity_eq!(ProjectSQLStageContext);
impl ProjectSQLStageContext {
    /// py: lines 505-532 (the dataclass `__init__` and its `__post_init__` check).
    #[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
    pub fn new(
        block: Arc<ProjectSQLPlanRef>,
        ports: Vec<Arc<ProjectSQLStagePort>>,
        symbols: Vec<Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>>,
    ) -> Result<Self, crate::_project::project_sql_plan::Raised> {
        let by_port: indexmap::IndexMap<_, _> =
            ports.iter().map(|p| (p.r#ref.clone(), p.clone())).collect();
        let by_symbol: indexmap::IndexMap<_, _> = symbols
            .iter()
            .map(|s| (s.r#ref.clone(), s.clone()))
            .collect();
        let subjects: std::collections::HashSet<_> = symbols.iter().map(|s| &s.subject).collect();
        if by_port.len() != ports.len()
            || by_symbol.len() != symbols.len()
            || by_symbol.len() != by_port.len()
            || subjects.len() != by_port.len()
            || ports.iter().any(|p| !Arc::ptr_eq(&p.block, &block))
            || symbols
                .iter()
                .any(|s| !Arc::ptr_eq(&s.scope, &block) || !by_port.contains_key(&s.subject))
        {
            return Err(crate::_project::project_sql_plan::Raised::value_error(
                "Stage context requires exact local ports and symbols.",
            ));
        }
        Ok(Self {
            block,
            ports,
            symbols,
            _ports: by_port,
            _symbols: by_symbol,
        })
    }
    /// py: line 534
    pub fn lookup(
        &self,
        r#ref: &Arc<ProjectSQLPlanRef>,
    ) -> Result<Arc<ProjectSQLStagePort>, crate::_project::project_sql_plan::Raised> {
        let symbol = self._symbols.get(r#ref);
        let port = self._ports.get(symbol.map_or(r#ref, |s| &s.subject));
        match port {
            Some(port)
                if Arc::ptr_eq(&port.block, &self.block)
                    && symbol.is_none_or(|s| Arc::ptr_eq(&s.scope, &self.block)) =>
            {
                Ok(port.clone())
            }
            _ => Err(crate::_project::project_sql_plan::Raised::value_error(
                "Reference is not a member of this SELECT-block scope.",
            )),
        }
    }
}

/// py: `_project/project_sql_plan_expressions.py:547`
pub struct ProjectSQLLetValue {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite,
    pub expression: Arc<ProjectSQLPlanRef>,
    pub port: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLLetValue);

/// py: `_project/project_sql_plan_expressions.py:555`
pub struct ProjectSQLFilter {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub site: crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2,
    pub predicate: Arc<ProjectSQLPlanRef>,
    pub retention_effects: Vec<Arc<pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect>>,
}
pyvalue::identity_eq!(ProjectSQLFilter);

/// py: `_project/project_sql_plan_expressions.py:569`
pub struct ProjectSQLExpressionDemand {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub subject: Arc<ProjectSQLPlanRef>,
    pub site: ProjectSQLSite,
    pub expression: Expr,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub operand_types: Vec<Arc<pietto_semantic::semantic::model::ValueType>>,
    pub origin: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLExpressionDemand);

/// py: `_project/project_sql_plan_expressions.py:580`
pub struct ProjectSQLStageValueDemand {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub subject: Arc<ProjectSQLPlanRef>,
    pub block: Arc<ProjectSQLPlanRef>,
    pub type_evidence: crate::py::ProjectRowFieldOrValueType,
    pub origin: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLStageValueDemand);

/// py: `_project/project_sql_plan_expressions.py:589`
pub struct ProjectSQLFilterDemand {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub subject: Arc<ProjectSQLPlanRef>,
    pub site: crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub retention_effects: Vec<Arc<pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect>>,
    pub origin: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLFilterDemand);

/// py: `_project/project_sql_plan_expressions.py:605`
pub struct ProjectSQLScopeDemand {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub subject: Arc<ProjectSQLPlanRef>,
    pub predecessor: Arc<ProjectSQLPlanRef>,
    pub inputs: Vec<Arc<ProjectSQLPlanRef>>,
    pub exports: Vec<Arc<ProjectSQLPlanRef>>,
    pub origin: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLScopeDemand);

/// py: `_project/project_sql_plan_expressions.py:615`
pub struct ProjectSQLRowAuthority {
    pub input_schema: Arc<pietto_project_core::_project::model::ProjectRowSchema>,
    pub let_scope: Arc<pietto_project_core::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub lets: Vec<Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleLetBindingFact>>,
    pub selections: Vec<Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>>,
    pub selected_evidence: Vec<Option<crate::py::ProjectModuleSelectExpressionFactOrProjectNoJoinScalarExpressionEtc5a9c26>>,
    pub selected_references: Vec<Vec<Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>>,
    pub r#where: Option<crate::py::ProjectModuleWhereFactOrProjectNoJoinScalarExpression>,
    pub where_references: Vec<Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>,
}
pyvalue::identity_eq!(ProjectSQLRowAuthority);

/// py: `_project/project_sql_plan_expressions.py:635`
pub struct ProjectSQLJoinedRowAuthority {
    pub binding_environment: Arc<pietto_project_core::_project::project_scalar_bindings::ProjectJoinedScalarBindingEnvironment>,
    pub namespaces: Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedLetNamespaces>,
    pub lets: Vec<Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetValue>>,
    pub selections: Vec<Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>>,
    pub selected_evidence: Vec<Option<crate::py::ProjectConcreteJoinedNamespaceExpressionOrProjectModuleNestedCarryFactEtc5bca2f>>,
    pub selected_references: Vec<Vec<crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29>>,
    pub r#where: Option<Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>>,
    pub where_references: Vec<pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution>,
}
pyvalue::identity_eq!(ProjectSQLJoinedRowAuthority);

/// py: `_project/project_sql_plan_expressions.py:656`
pub fn row_authority(
    ast: &Ast,
    completed: &Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
) -> Result<
    Option<crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority>,
    crate::_project::project_sql_plan::Raised,
> {
    use crate::_project::project_sql_plan::Raised;
    use crate::py::ProjectConcreteJoinedNamespaceExpressionOrProjectModuleNestedCarryFactEtc5bca2f as JoinedSelected;
    use crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29 as JoinedReference;
    use crate::py::ProjectModuleSelectExpressionFactOrProjectNoJoinScalarExpressionEtc5a9c26 as Selected;
    use crate::py::ProjectModuleWhereFactOrProjectNoJoinScalarExpression as Where;
    use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as Authority;
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectNestedCarryReference as CarryRef;
    use pietto_project_core::_project::project_final_outputs::{
        ProjectCompletedOutputSource as Output, ProjectFinalOutputRoot as Root,
    };
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as E;
    let facts = match entry {
        E::ProjectIRReusedEffectiveOutput(e) => Some(e.semantic_entry.fragment.semantic_facts()),
        E::ProjectIRReboundExistingOutput(e) => Some(e.semantic_entry.fragment.semantic_facts()),
        _ => None,
    };
    if let Some(facts) = facts {
        let (Some(state), Some(let_scope)) = (&facts.input_state, &facts.let_scope_facts) else {
            return Ok(None);
        };
        let Some(schema) = &state.schema else {
            return Ok(None);
        };
        if !let_scope
            .input_state
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(s, state))
            || facts.select_expressions.len() != facts.select_facts.len()
            || facts
                .select_expressions
                .iter()
                .zip(&facts.select_facts)
                .any(|(context, selection)| !Arc::ptr_eq(&context.selection, selection))
        {
            return Ok(None);
        }
        return Ok(Some(Authority::ProjectSQLRowAuthority(Arc::new(
            ProjectSQLRowAuthority {
                input_schema: schema.clone(),
                let_scope: let_scope.clone(),
                lets: facts.let_bindings.clone(),
                selections: facts.select_facts.clone(),
                selected_evidence: facts
                    .select_expressions
                    .iter()
                    .cloned()
                    .map(|e| Some(Selected::ProjectModuleSelectExpressionFact(e)))
                    .collect(),
                selected_references: facts
                    .select_facts
                    .iter()
                    .map(|f| f.references.clone())
                    .collect(),
                r#where: facts.where_fact.clone().map(Where::ProjectModuleWhereFact),
                where_references: facts
                    .where_fact
                    .as_ref()
                    .map(|w| w.references.clone())
                    .unwrap_or_default(),
            },
        ))));
    }
    let E::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
        return Ok(None);
    };
    let semantic = &entry.semantic_entry;
    match &semantic.root {
        Root::ProjectConcreteJoinedQualify(root) => {
            let tail = &root.window_stage.input_aggregation.input_filter;
            let namespaces = &tail.joined_semantics.namespaces;
            let mut joined_selected = Vec::new();
            for output in &semantic.fields {
                joined_selected.push(match &output.source {
                    Output::ProjectConcreteJoinedNamespaceExpression(value) => Some(
                        JoinedSelected::ProjectConcreteJoinedNamespaceExpression(value.clone()),
                    ),
                    Output::ProjectModuleNestedCarryFact(value) => {
                        if !matches!(
                            &value.reference,
                            CarryRef::ProjectScalarReferenceResolution(_)
                        ) {
                            return Err(Raised::value_error(
                                "Joined nested carry lost its namespace resolution.",
                            ));
                        }
                        Some(JoinedSelected::ProjectModuleNestedCarryFact(value.clone()))
                    }
                    _ => None,
                });
            }
            let selected_references = joined_selected
                .iter()
                .map(|value| match value {
                    None => Vec::new(),
                    Some(JoinedSelected::ProjectConcreteJoinedNamespaceExpression(value)) => value
                        .resolutions
                        .iter()
                        .cloned()
                        .map(JoinedReference::ProjectJoinedNamespaceReferenceResolution)
                        .collect(),
                    Some(JoinedSelected::ProjectModuleNestedCarryFact(value)) => {
                        match &value.reference {
                            CarryRef::ProjectScalarReferenceResolution(r) => {
                                vec![JoinedReference::ProjectScalarReferenceResolution(r.clone())]
                            }
                            _ => unreachable!("checked above"),
                        }
                    }
                })
                .collect();
            Ok(Some(Authority::ProjectSQLJoinedRowAuthority(Arc::new(
                ProjectSQLJoinedRowAuthority {
                    binding_environment: namespaces.binding_environment.clone(),
                    namespaces: namespaces.clone(),
                    lets: namespaces.values.clone(),
                    selections: semantic
                        .fields
                        .iter()
                        .map(|f| f.select_fact.clone())
                        .collect(),
                    selected_evidence: joined_selected,
                    selected_references,
                    r#where: tail.expression_analysis.clone(),
                    where_references: tail
                        .expression_analysis
                        .as_ref()
                        .map(|e| e.resolutions.clone())
                        .unwrap_or_default(),
                },
            ))))
        }
        Root::ProjectConcreteNoJoinReplay(root) => {
            let retained: Vec<_> = completed
                .roots
                .row_references
                .iter()
                .filter(|r| Arc::ptr_eq(&r.entry, semantic))
                .collect();
            let [retained] = retained[..] else {
                return Ok(None);
            };
            // A carried nested field has evidence only as a SELECT DISTINCT item
            // (D73.05); selected otherwise without JOIN inputs it stays BLOCKED.
            let distinct = {
                use pietto_ast::ast_nodes::Definition as D;
                use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
                match &semantic.owner.definition {
                    O::Definition(D::TableDef(id)) => ast.get(*id).distinct_clause.is_some(),
                    O::Definition(D::QueryDef(id)) => ast.get(*id).distinct_clause.is_some(),
                    _ => false,
                }
            };
            let selected: Vec<Option<Selected>> = semantic
                .fields
                .iter()
                .map(|output| match &output.source {
                    Output::ProjectNoJoinScalarExpression(value) => {
                        Some(Selected::ProjectNoJoinScalarExpression(value.clone()))
                    }
                    Output::ProjectModuleNestedCarryFact(value) if distinct => {
                        Some(Selected::ProjectModuleNestedCarryFact(value.clone()))
                    }
                    _ => None,
                })
                .collect();
            crate::_project::project_sql_plan::strict_zip(&[
                selected.len(),
                retained.selections.len(),
            ])?;
            // A carried nested field (D73.05) reads its one carry reference.
            let selected_references = selected
                .iter()
                .zip(&retained.selections)
                .map(|(value, references)| match value {
                    Some(Selected::ProjectModuleNestedCarryFact(value)) => {
                        match &value.reference {
                            CarryRef::ProjectModuleExpressionReferenceFact(r) => vec![r.clone()],
                            // shortcut: Python's `cast` keeps any object; no other carry reaches here.
                            _ => unreachable!("a no-join carry reads a module reference fact"),
                        }
                    }
                    _ => references.clone(),
                })
                .collect();
            Ok(Some(Authority::ProjectSQLRowAuthority(Arc::new(
                ProjectSQLRowAuthority {
                    input_schema: root.input_schema.clone(),
                    let_scope: root.let_scope.clone(),
                    lets: retained.let_bindings.clone(),
                    selections: semantic
                        .fields
                        .iter()
                        .map(|f| f.select_fact.clone())
                        .collect(),
                    selected_evidence: selected,
                    selected_references,
                    r#where: root
                        .r#where
                        .expression_analysis
                        .clone()
                        .map(Where::ProjectNoJoinScalarExpression),
                    where_references: retained.r#where.clone(),
                },
            ))))
        }
    }
}

/// py: `_project/project_sql_plan_expressions.py:780`
/// Use the original ordered IR compatibility proof for a rebound consumer.
pub fn input_keys(
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    authority: &ProjectSQLRowAuthority,
    ports: &[Arc<crate::_project::project_sql_plan::ProjectSQLPort>],
) -> Result<
    Vec<Arc<pietto_project_core::_project::model::ProjectRowField>>,
    crate::_project::project_sql_plan::Raised,
> {
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as Rel;
    use pietto_qbir::_project::project_query_block_ir::{
        ProjectIRActiveRowOutput as Active, ProjectIRConcreteQueryBlockEntry as E,
    };
    let E::ProjectIRReboundExistingOutput(entry) = entry else {
        return Ok(ports
            .iter()
            .map(|port| port.field.evidence.clone())
            .collect());
    };
    let compatibility = &entry.relation_input.compatibility;
    let required: Vec<_> = authority.input_schema.fields.values().collect();
    let same_output = |output: &Rel| match (output, &compatibility.output) {
        (Rel::ProjectIRRelationRowOutput(a), Active::ProjectIRRelationRowOutput(b)) => {
            Arc::ptr_eq(a, b)
        }
        (
            Rel::ProjectIRRelationalRowOutputExtension(a),
            Active::ProjectIRQueryBlockRowOutput(b),
        ) => std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b)),
        _ => false,
    };
    if !compatibility.satisfied()
        || compatibility.required_fields.len() != required.len()
        || compatibility
            .required_fields
            .iter()
            .zip(&required)
            .any(|(a, b)| !Arc::ptr_eq(a, b))
        || ports.len() != required.len()
        || ports.iter().any(|port| !same_output(&port.field.output))
    {
        return Err(crate::_project::project_sql_plan::Raised::value_error(
            "Rebound input lost its original field compatibility proof",
        ));
    }
    Ok(compatibility.required_fields.clone())
}

/// py: `_project/project_sql_plan_expressions.py:804`
pub fn evidence_types(
    ast: &Ast,
    evidence: &ProjectSQLScalarEvidence,
) -> Result<
    indexmap::IndexMap<Expr, Arc<pietto_semantic::semantic::model::ValueType>>,
    crate::_project::project_sql_plan::Raised,
> {
    use crate::_project::project_sql_plan_aggregation::Evidence as A;
    use ProjectSQLOrdinaryEvidence as O;
    use ProjectSQLScalarEvidence as E;
    Ok(match evidence {
        E::ProjectModuleNestedCarryFact(fact) => fact.value_types(ast),
        E::Qualify(value) => crate::_project::project_sql_plan_windows::qualify_types(value)?,
        E::Evidence(A::ProjectAggregateExpressionAnalysis(analysis)) => {
            analysis.argument_value_types.clone()
        }
        E::Evidence(A::ProjectJoinedSatisfyingAnalysis(analysis)) => analysis.value_types.clone(),
        E::ProjectSQLOrdinaryEvidence(O::ProjectModuleLetBindingFact(fact)) => {
            fact.scope_facts.expression_value_types.clone()
        }
        E::ProjectSQLOrdinaryEvidence(O::ProjectNoJoinScalarExpression(value)) => {
            value.value_types.clone()
        }
        E::ProjectJoinedLetValue(value) => value.value_types.clone(),
        E::ProjectConcreteJoinedNamespaceExpression(value)
        | E::Evidence(A::ProjectConcreteJoinedNamespaceExpression(value)) => {
            value.value_types.clone()
        }
        E::ProjectJoinCondition(condition) => condition.value_types.clone(),
        E::ProjectSQLOrdinaryEvidence(O::ProjectModuleSelectExpressionFact(fact)) => {
            fact.expression_value_types.clone()
        }
        E::ProjectSQLOrdinaryEvidence(O::ProjectModuleWhereFact(fact)) => {
            fact.expression_value_types.clone()
        }
        E::Evidence(A::ProjectAggregateCompositionResultFact(fact)) => {
            fact.expression_value_types.clone()
        }
        E::Evidence(A::SatisfyingResultPredicateInfo(info)) => info.expression_value_types.clone(),
    })
}

/// py: `_project/project_sql_plan_expressions.py:832`
///
/// Over aggregation's `Reference` domain (expression, module reference fact, joined
/// namespace resolution, clause dependency, satisfying references); a window reference reads
/// `windows::reference_expression` and a join-condition reference its `expression` directly.
pub fn reference_expression(
    ast: &Ast,
    reference: &crate::_project::project_sql_plan_aggregation::Reference,
) -> Result<Expr, crate::_project::project_sql_plan::Raised> {
    crate::_project::project_sql_plan_aggregation::_reference_expression(ast, reference)
}

/// A joined row site's reference as aggregation's `Reference`.
pub fn joined_reference(
    reference: &crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29,
) -> crate::_project::project_sql_plan_aggregation::Reference {
    use crate::_project::project_sql_plan_aggregation::Reference as R;
    use crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29 as J;
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as N;
    R::ProjectJoinedNamespaceReferenceResolution(match reference {
        J::ProjectJoinedNamespaceReferenceResolution(r) => r.clone(),
        J::ProjectScalarReferenceResolution(r) => N::ProjectScalarReferenceResolution(r.clone()),
    })
}

/// py: `_project/project_sql_plan_expressions.py:864`
pub fn reference_key(
    reference: &crate::_project::project_sql_plan_aggregation::Reference,
) -> Result<
    Option<crate::_project::project_sql_plan_windows::StageKey>,
    crate::_project::project_sql_plan::Raised,
> {
    use crate::_project::project_sql_plan::Raised;
    use crate::_project::project_sql_plan_aggregation::Reference as R;
    use crate::_project::project_sql_plan_windows::StageKey as K;
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as N;
    let missing = |class: &str| {
        Raised::new(
            "AttributeError",
            &format!("'{class}' object has no attribute 'target'"),
        )
    };
    Ok(match reference {
        R::ProjectModuleExpressionReferenceFact(fact) => {
            match (&fact.input_field, fact.let_candidates.as_slice()) {
                (Some(field), _) => Some(K::ProjectRowField(field.clone())),
                (None, [binding]) => Some(K::LetBinding(*binding)),
                (None, _) => None,
            }
        }
        R::ProjectJoinedNamespaceReferenceResolution(N::ProjectJoinedLetReferenceResolution(r)) => {
            Some(K::ProjectJoinedLetOccurrence(r.target.occurrence.clone()))
        }
        R::ProjectJoinedNamespaceReferenceResolution(N::ProjectScalarReferenceResolution(r)) => {
            r.target.clone().map(K::ProjectScalarEnvironmentField)
        }
        R::Expression(expression) => return Err(missing(expression.kind().name())),
        R::ProjectRelationClauseDependencyFact(_) => {
            return Err(missing("ProjectRelationClauseDependencyFact"));
        }
        R::ProjectJoinedSatisfyingOutputReference(_) => {
            return Err(missing("ProjectJoinedSatisfyingOutputReference"));
        }
        R::ProjectJoinedSatisfyingAggregateReference(_) => {
            return Err(missing("ProjectJoinedSatisfyingAggregateReference"));
        }
    })
}

/// py: `_project/project_sql_plan_expressions.py:876`
pub fn stage_key_label(
    ast: &Ast,
    key: &crate::_project::project_sql_plan_windows::StageKey,
) -> Result<String, crate::_project::project_sql_plan::Raised> {
    use crate::_project::project_sql_plan::Raised;
    use crate::_project::project_sql_plan_aggregation::{GroupKey as G, ResultKey as R};
    use crate::_project::project_sql_plan_windows::{Source as W, StageKey as K};
    Ok(match key {
        K::ResultKey(R::CallExpr(_)) => "aggregate_result".to_owned(),
        K::Source(W::ProjectModuleWindowOutputFact(fact)) => {
            fact.output_name.clone().ok_or_else(|| {
                Raised::value_error("Selected window port lost its authored output name")
            })?
        }
        K::Source(_) => "window_result".to_owned(),
        K::ResultKey(R::SelectItem(item)) => ast.get(*item).alias.clone().ok_or_else(|| {
            Raised::value_error("Aggregate result ports require an authored alias")
        })?,
        K::ResultKey(R::GroupKey(G::ProjectGroupKeyFact(k))) => k.field_identity.clone(),
        K::ResultKey(R::GroupKey(G::ProjectComputedGroupKeyFact(k))) => k.field_identity(),
        K::ResultKey(R::GroupKey(G::ProjectJoinedGroupKeyOccurrence(k))) => {
            k.field_semantics.scalar_field.evidence.name.clone()
        }
        K::ResultKey(R::GroupKey(G::ProjectJoinedComputedGroupKeyOccurrence(k))) => {
            ast.get(k.let_value().occurrence.binding).name.clone()
        }
        K::ProjectScalarEnvironmentField(field) => field.evidence.name.clone(),
        K::ProjectJoinedLetOccurrence(occurrence) => ast.get(occurrence.binding).name.clone(),
        K::ProjectRowField(field) => field.name.clone(),
        K::LetBinding(binding) => ast.get(*binding).name.clone(),
    })
}

/// py: `_project/project_sql_plan_expressions.py:910`
pub fn list_parts(
    ast: &Ast,
    expression: Expr,
    nested: &dyn Fn(Expr) -> bool,
) -> Option<(String, Expr, Option<Expr>, Option<Expr>)> {
    use pietto_ast::ast_nodes::{Expr, NameOrDotted};
    let Expr::CallExpr(id) = expression else {
        return None;
    };
    if let Some(generator) =
        pietto_semantic::semantic::aggregates::list_generator_of(ast, expression)
    {
        let generator = ast.get(generator);
        let read = Expr::DottedNameExpr(generator.source_read?);
        let any = matches!(ast.get(id).callee, NameOrDotted::NameExpr(name) if ast.get(name).name == "any");
        return Some(if any {
            ("any".to_owned(), read, Some(generator.body), None)
        } else {
            (
                "sum".to_owned(),
                read,
                Some(generator.body),
                generator.condition,
            )
        });
    }
    let call = ast.get(id);
    match (call.callee, call.arguments.as_slice()) {
        (NameOrDotted::NameExpr(name), [argument @ Expr::DottedNameExpr(_)])
            if ast.get(name).name == "len"
                && call.aggregate_order_by.is_empty()
                && nested(*argument) =>
        {
            Some(("len".to_owned(), *argument, None, None))
        }
        _ => None,
    }
}

/// py: `_project/project_sql_plan_expressions.py:939`
pub fn scalar_children(
    ast: &Ast,
    expression: Expr,
    nested: &dyn Fn(Expr) -> bool,
) -> Result<Vec<Expr>, crate::_project::project_sql_plan::Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan_requirements::calls::hit("row.scalar_children");
    #[cfg(test)]
    pietto_semantic::forge_counters::hit("project_sql_plan_expressions.scalar_children");
    use pietto_ast::ast_nodes::Expr;
    if !_KNOWN_EXPRESSIONS.contains(&expression.kind()) {
        return Err(crate::_project::project_sql_plan::Raised::value_error(
            &format!(
                "Unsupported scalar expression: {}",
                expression.kind().name()
            ),
        ));
    }
    if let Some((_, _, body, condition)) = list_parts(ast, expression, nested) {
        return Ok(body.into_iter().chain(condition).collect());
    }
    Ok(match expression {
        Expr::AnyExpr(id) => vec![ast.get(id).predicate],
        Expr::BinaryExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::UnaryExpr(id) => vec![ast.get(id).operand],
        Expr::IsNullExpr(id) => vec![ast.get(id).value],
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            vec![node.value, node.lower, node.upper]
        }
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
        Expr::CallExpr(id) => ast.get(id).arguments.clone(),
        _ => Vec::new(),
    })
}

/// py: `_project/project_sql_plan_expressions.py:968`
pub fn scalar_nodes(
    ast: &Ast,
    expression: Expr,
    leaves: &[Expr],
    nested: &dyn Fn(Expr) -> bool,
) -> Result<Vec<Expr>, crate::_project::project_sql_plan::Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan_requirements::calls::hit("row.scalar_nodes");
    #[cfg(test)]
    pietto_semantic::forge_counters::hit("project_sql_plan_expressions.scalar_nodes");
    let mut pending = vec![expression];
    let mut result = Vec::new();
    while let Some(node) = pending.pop() {
        if !_KNOWN_EXPRESSIONS.contains(&node.kind()) {
            return Err(crate::_project::project_sql_plan::Raised::value_error(
                &format!("Unsupported scalar expression: {}", node.kind().name()),
            ));
        }
        result.push(node);
        if !leaves.iter().any(|leaf| leaf.raw() == node.raw()) {
            pending.extend(scalar_children(ast, node, nested)?.into_iter().rev());
        }
    }
    Ok(result)
}

/// py: `_project/project_sql_plan_expressions.py:986`
///
/// Keyed by the read's node identity (Python's `id(leaf)`). `leaves` are not walked into.
pub fn element_reads(
    ast: &Ast,
    expression: Expr,
    leaves: &[Expr],
    nested: &dyn Fn(Expr) -> bool,
) -> Result<
    indexmap::IndexMap<pietto_ast::ast_nodes::NodeId, (Expr, String)>,
    crate::_project::project_sql_plan::Raised,
> {
    use pietto_ast::ast_nodes::Expr;
    let mut found = indexmap::IndexMap::new();
    for node in scalar_nodes(ast, expression, leaves, nested)? {
        let parts = list_parts(ast, node, nested);
        let generator = pietto_semantic::semantic::aggregates::list_generator_of(ast, node);
        let (Some((_, _, body, condition)), Some(generator)) = (parts, generator) else {
            continue;
        };
        let binding = &ast.get(generator).binding_name;
        for child in [body, condition].into_iter().flatten() {
            for leaf in scalar_nodes(ast, child, &[], &|_| false)? {
                if let Expr::DottedNameExpr(id) = leaf
                    && let [first, second] = ast.get(id).parts.as_slice()
                    && first == binding
                {
                    found.insert(leaf.raw(), (node, second.clone()));
                }
            }
        }
    }
    Ok(found)
}

/// py: `_project/project_sql_plan_expressions.py:1010`
#[derive(Debug)]
pub struct CompiledExpressionPrimitive {
    pub value: crate::_project::project_sql_emission_parameters::PyValue,
    pub operator: Option<String>,
    pub negated: bool,
}
pyvalue::identity_eq!(CompiledExpressionPrimitive);

/// py: `_project/project_sql_plan_expressions.py:1019`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CompiledPlanValue {
    CompiledLiteral(Arc<CompiledLiteral>),
    CompiledBoundLiteral(Arc<CompiledBoundLiteral>),
    CompiledParameterRead(Arc<CompiledParameterRead>),
    CompiledPlanValueBase(Arc<CompiledPlanValueBase>),
}
impl CompiledPlanValue {
    /// `value.ref`.
    pub fn r#ref(
        &self,
    ) -> &Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>
    {
        match self {
            Self::CompiledLiteral(v) => &v.r#ref,
            Self::CompiledBoundLiteral(v) => &v.r#ref,
            Self::CompiledParameterRead(v) => &v.r#ref,
            Self::CompiledPlanValueBase(v) => &v.r#ref,
        }
    }
    /// `value.value_type`.
    pub fn value_type(&self) -> &Arc<pietto_semantic::semantic::model::ValueType> {
        match self {
            Self::CompiledLiteral(v) => &v.value_type,
            Self::CompiledBoundLiteral(v) => &v.value_type,
            Self::CompiledParameterRead(v) => &v.value_type,
            Self::CompiledPlanValueBase(v) => &v.value_type,
        }
    }
    /// `value.expression`.
    pub fn expression(&self) -> &Arc<CompiledExpressionPrimitive> {
        match self {
            Self::CompiledLiteral(v) => &v.expression,
            Self::CompiledBoundLiteral(v) => &v.expression,
            Self::CompiledParameterRead(v) => &v.expression,
            Self::CompiledPlanValueBase(v) => &v.expression,
        }
    }
}
/// The base class's own instances.
#[derive(Debug)]
pub struct CompiledPlanValueBase {
    pub r#ref:
        Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Arc<CompiledExpressionPrimitive>,
    pub operands:
        Vec<Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>>,
}
pyvalue::identity_eq!(CompiledPlanValueBase);

/// py: `_project/project_sql_plan_expressions.py:1027`
#[derive(Debug)]
pub struct CompiledLiteral {
    pub r#ref:
        Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Arc<CompiledExpressionPrimitive>,
    pub operands:
        Vec<Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>>,
}
pyvalue::identity_eq!(CompiledLiteral);

/// py: `_project/project_sql_plan_expressions.py:1032`
#[derive(Debug)]
pub struct CompiledBoundLiteral {
    pub r#ref:
        Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Arc<CompiledExpressionPrimitive>,
    pub operands:
        Vec<Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>>,
    pub r#use: Arc<crate::_project::project_sql_plan::CompiledBindUse>,
}
pyvalue::identity_eq!(CompiledBoundLiteral);

/// py: `_project/project_sql_plan_expressions.py:1037`
#[derive(Debug)]
pub struct CompiledQueryParameter {
    pub ordinal: i64,
    pub label: String,
    pub tag: String,
    pub nullable: bool,
    pub decimal: Option<(i64, i64)>,
}
pyvalue::identity_eq!(CompiledQueryParameter);

/// py: `_project/project_sql_plan_expressions.py:1048`
#[derive(Debug)]
pub struct CompiledParameterRead {
    pub r#ref:
        Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>,
    pub value_type: Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: Arc<CompiledExpressionPrimitive>,
    pub operands:
        Vec<Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>>,
    pub parameter: Arc<CompiledQueryParameter>,
}
pyvalue::identity_eq!(CompiledParameterRead);
