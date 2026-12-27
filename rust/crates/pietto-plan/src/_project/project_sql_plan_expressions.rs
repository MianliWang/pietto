//! Mirror of `pietto._project.project_sql_plan_expressions` (`src/pietto/_project/project_sql_plan_expressions.py`, 1049 lines; Pietto 191f0eed).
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
    ProjectModuleLetBindingFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleLetBindingFact>),
    ProjectModuleSelectExpressionFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectExpressionFact>),
    ProjectModuleWhereFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWhereFact>),
    ProjectNoJoinScalarExpression(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinScalarExpression>),
}

/// py: `_project/project_sql_plan_expressions.py:123`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectSQLScalarEvidence {
    ProjectSQLOrdinaryEvidence(crate::_project::project_sql_plan_expressions::ProjectSQLOrdinaryEvidence),
    ProjectModuleNestedCarryFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact>),
    ProjectJoinedLetValue(std::sync::Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetValue>),
    ProjectConcreteJoinedNamespaceExpression(std::sync::Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>),
    ProjectJoinCondition(std::sync::Arc<pietto_project_core::_project::project_join_conditions::ProjectJoinCondition>),
    Evidence(crate::_project::project_sql_plan_aggregation::Evidence),
    Qualify(crate::_project::project_sql_plan_windows::Qualify),
}

/// py: `_project/project_sql_plan_expressions.py:134`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLExpressionRole {
    /// `MATCH`
    Match,
    /// `LET`
    Let,
    /// `WHERE`
    Where,
    /// `SELECT`
    Select,
    /// `AGGREGATE_ARGUMENT`
    AggregateArgument,
    /// `SATISFYING`
    Satisfying,
    /// `QUALIFY`
    Qualify,
    /// `ORDER`: a computed ORDER BY key, a hidden value of its relation's projection.
    Order,
}
impl ProjectSQLExpressionRole {
    pub const ALL: &'static [Self] = &[
        Self::Match,
        Self::Let,
        Self::Where,
        Self::Select,
        Self::AggregateArgument,
        Self::Satisfying,
        Self::Qualify,
        Self::Order,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Match => "match",
            Self::Let => "let",
            Self::Where => "where",
            Self::Select => "select",
            Self::AggregateArgument => "aggregate_argument",
            Self::Satisfying => "satisfying",
            Self::Qualify => "qualify",
            Self::Order => "order",
        }
    }
}
impl PartialOrd for ProjectSQLExpressionRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLExpressionRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_expressions.py:144`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLStageKind {
    /// `LET`
    Let,
    /// `WHERE`
    Where,
    /// `PROJECTION`
    Projection,
    /// `AGGREGATE`
    Aggregate,
    /// `SATISFYING`
    Satisfying,
    /// `WINDOW`
    Window,
    /// `QUALIFY`
    Qualify,
}
impl ProjectSQLStageKind {
    pub const ALL: &'static [Self] = &[
        Self::Let,
        Self::Where,
        Self::Projection,
        Self::Aggregate,
        Self::Satisfying,
        Self::Window,
        Self::Qualify,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Let => "let",
            Self::Where => "where",
            Self::Projection => "projection",
            Self::Aggregate => "aggregate",
            Self::Satisfying => "satisfying",
            Self::Window => "window",
            Self::Qualify => "qualify",
        }
    }
}
impl PartialOrd for ProjectSQLStageKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLStageKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_expressions.py:154`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLStagePortKind {
    /// `INPUT`
    Input,
    /// `EXPORT`
    Export,
}
impl ProjectSQLStagePortKind {
    pub const ALL: &'static [Self] = &[Self::Input, Self::Export];
    pub fn value(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Export => "export",
        }
    }
}
impl PartialOrd for ProjectSQLStagePortKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLStagePortKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_expressions.py:160`
pub struct ProjectSQLExpressionSite {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub owner: std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub role: crate::_project::project_sql_plan_expressions::ProjectSQLExpressionRole,
    pub ordinal: i64,
    pub occurrence: crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem,
    pub input_schema: std::sync::Arc<pietto_project_core::_project::model::ProjectRowSchema>,
    pub let_scope: std::sync::Arc<pietto_project_core::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub let_prefix: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>>,
    pub evidence: crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
    pub references: Vec<std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>,
}
impl PartialEq for ProjectSQLExpressionSite {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLExpressionSite {}
impl std::hash::Hash for ProjectSQLExpressionSite {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:175`
pub struct ProjectSQLJoinedSite {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub owner: std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub role: crate::_project::project_sql_plan_expressions::ProjectSQLExpressionRole,
    pub ordinal: i64,
    pub occurrence: crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem,
    pub namespace: std::sync::Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace>,
    pub evidence: crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155,
    pub references: Vec<crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29>,
}
impl PartialEq for ProjectSQLJoinedSite {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLJoinedSite {}
impl std::hash::Hash for ProjectSQLJoinedSite {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:195`
pub struct ProjectSQLMatchSite {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub owner:
        std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub role: crate::_project::project_sql_plan_expressions::ProjectSQLExpressionRole,
    pub ordinal: i64,
    pub occurrence: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinOnClause>,
    pub evidence: std::sync::Arc<
        pietto_project_core::_project::project_join_conditions::ProjectJoinCondition,
    >,
    pub references: Vec<
        std::sync::Arc<
            pietto_project_core::_project::project_join_conditions::ProjectJoinConditionReference,
        >,
    >,
}
impl PartialEq for ProjectSQLMatchSite {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLMatchSite {}
impl std::hash::Hash for ProjectSQLMatchSite {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:206`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLSite {
    ProjectSQLExpressionSite(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLExpressionSite>,
    ),
    ProjectSQLJoinedSite(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLJoinedSite>,
    ),
    ProjectSQLMatchSite(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLMatchSite>,
    ),
    ProjectSQLAggregateSite(
        std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateSite>,
    ),
    ProjectSQLQualifySite(
        std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLQualifySite>,
    ),
}

impl ProjectSQLSite {
    /// `site.ref`.
    pub fn r#ref(&self) -> &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef> {
        match self {
            Self::ProjectSQLExpressionSite(v) => &v.r#ref,
            Self::ProjectSQLJoinedSite(v) => &v.r#ref,
            Self::ProjectSQLMatchSite(v) => &v.r#ref,
            Self::ProjectSQLAggregateSite(v) => &v.r#ref,
            Self::ProjectSQLQualifySite(v) => &v.r#ref,
        }
    }
    /// `site.block`.
    pub fn block(&self) -> &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef> {
        match self {
            Self::ProjectSQLExpressionSite(v) => &v.block,
            Self::ProjectSQLJoinedSite(v) => &v.block,
            Self::ProjectSQLMatchSite(v) => &v.block,
            Self::ProjectSQLAggregateSite(v) => &v.block,
            Self::ProjectSQLQualifySite(v) => &v.block,
        }
    }
    /// `site.owner`.
    pub fn owner(
        &self,
    ) -> &std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>
    {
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
    pub fn role(&self) -> crate::_project::project_sql_plan_expressions::ProjectSQLExpressionRole {
        match self {
            Self::ProjectSQLExpressionSite(v) => v.role,
            Self::ProjectSQLJoinedSite(v) => v.role,
            Self::ProjectSQLMatchSite(v) => v.role,
            Self::ProjectSQLAggregateSite(v) => v.role,
            Self::ProjectSQLQualifySite(v) => v.role,
        }
    }
}

/// py: `_project/project_sql_plan_expressions.py:216`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLExpressionBase {
    ProjectSQLLiteral(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLLiteral>,
    ),
    ProjectSQLBoundLiteral(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLBoundLiteral>,
    ),
    ProjectSQLParameterRead(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLParameterRead>,
    ),
    ProjectSQLReference(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLReference>,
    ),
    ProjectSQLJoinedReference(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLJoinedReference>,
    ),
    ProjectSQLMatchReference(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLMatchReference>,
    ),
    ProjectSQLUnary(std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLUnary>),
    ProjectSQLBinary(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLBinary>,
    ),
    ProjectSQLComparison(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLComparison>,
    ),
    ProjectSQLIsNull(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLIsNull>,
    ),
    ProjectSQLBetween(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLBetween>,
    ),
    ProjectSQLConditional(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLConditional>,
    ),
    ProjectSQLMembership(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLMembership>,
    ),
    ProjectSQLAny(std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLAny>),
    ProjectSQLAnyReference(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLAnyReference>,
    ),
    ProjectSQLRelationExists(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLRelationExists>,
    ),
    ProjectSQLRelationScalar(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLRelationScalar>,
    ),
    ProjectSQLRelationMembership(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLRelationMembership>,
    ),
    ProjectSQLCapturedField(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLCapturedField>,
    ),
    ProjectSQLCast(std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLCast>),
    ProjectSQLScalarCall(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLScalarCall>,
    ),
    ProjectSQLListOperation(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLListOperation>,
    ),
    ProjectSQLElementReference(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLElementReference>,
    ),
}
impl ProjectSQLExpressionBase {}

/// py: `_project/project_sql_plan_expressions.py:223`
pub struct ProjectSQLLiteral {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LiteralExpr>,
}
impl PartialEq for ProjectSQLLiteral {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLLiteral {}
impl std::hash::Hash for ProjectSQLLiteral {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:228`
pub struct ProjectSQLBoundLiteral {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LiteralExpr>,
    pub r#use: std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLBindUse>,
}
impl PartialEq for ProjectSQLBoundLiteral {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLBoundLiteral {}
impl std::hash::Hash for ProjectSQLBoundLiteral {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:234`
#[derive(Debug)]
pub struct ProjectSQLQueryParameter {
    pub owner:
        std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub ordinal: i64,
    pub declaration: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryParameter>,
    pub tag: String,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub decimal: Option<(i64, i64)>,
}
impl PartialEq for ProjectSQLQueryParameter {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLQueryParameter {}
impl std::hash::Hash for ProjectSQLQueryParameter {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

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
impl PartialEq for ProjectSQLCountRead {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLCountRead {}
impl std::hash::Hash for ProjectSQLCountRead {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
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
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ParameterRefExpr>,
    pub parameter:
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLQueryParameter>,
}
impl PartialEq for ProjectSQLParameterRead {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLParameterRead {}
impl std::hash::Hash for ProjectSQLParameterRead {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:255`
pub struct ProjectSQLReference {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub reference: std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>,
    pub port: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
}
impl PartialEq for ProjectSQLReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLReference {}
impl std::hash::Hash for ProjectSQLReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:263`
pub struct ProjectSQLJoinedReference {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub reference: pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution,
    pub port: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
}
impl PartialEq for ProjectSQLJoinedReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLJoinedReference {}
impl std::hash::Hash for ProjectSQLJoinedReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:271`
pub struct ProjectSQLMatchReference {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub reference: std::sync::Arc<
        pietto_project_core::_project::project_join_conditions::ProjectJoinConditionReference,
    >,
    pub port: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
}
impl PartialEq for ProjectSQLMatchReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLMatchReference {}
impl std::hash::Hash for ProjectSQLMatchReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:279`
pub struct ProjectSQLUnary {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::UnaryExpr>,
    pub operand: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLUnary {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLUnary {}
impl std::hash::Hash for ProjectSQLUnary {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:285`
pub struct ProjectSQLBinary {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::BinaryExpr>,
    pub left: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub right: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLBinary {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLBinary {}
impl std::hash::Hash for ProjectSQLBinary {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:292`
pub struct ProjectSQLComparison {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ComparisonExpr>,
    pub left: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub right: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLComparison {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLComparison {}
impl std::hash::Hash for ProjectSQLComparison {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:299`
pub struct ProjectSQLIsNull {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::IsNullExpr>,
    pub value: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLIsNull {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLIsNull {}
impl std::hash::Hash for ProjectSQLIsNull {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:305`
pub struct ProjectSQLBetween {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::BetweenExpr>,
    pub value: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub lower: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub upper: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLBetween {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLBetween {}
impl std::hash::Hash for ProjectSQLBetween {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:313`
pub struct ProjectSQLConditional {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ConditionalExpr>,
    pub when_true: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub condition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub when_false: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLConditional {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLConditional {}
impl std::hash::Hash for ProjectSQLConditional {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:321`
pub struct ProjectSQLMembership {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::MembershipExpr>,
    pub value: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub options: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLMembership {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLMembership {}
impl std::hash::Hash for ProjectSQLMembership {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:328`
pub struct ProjectSQLAny {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AnyExpr>,
    pub r#use: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub predicate: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub evidence: std::sync::Arc<pietto_project_core::_project::existence_values::ProjectAnyValue>,
}
impl PartialEq for ProjectSQLAny {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLAny {}
impl std::hash::Hash for ProjectSQLAny {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:338`
pub struct ProjectSQLAnyReference {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub reference:
        std::sync::Arc<pietto_project_core::_project::existence_values::ProjectAnyReference>,
    pub r#use: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub position: Option<i64>,
    pub port: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLAnyReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLAnyReference {}
impl std::hash::Hash for ProjectSQLAnyReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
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
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::RelationExistsExpr>,
    pub r#use: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLRelationExists {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLRelationExists {}
impl std::hash::Hash for ProjectSQLRelationExists {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:374`
pub struct ProjectSQLRelationScalar {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::RelationScalarExpr>,
    pub r#use: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLRelationScalar {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLRelationScalar {}
impl std::hash::Hash for ProjectSQLRelationScalar {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:382`
pub struct ProjectSQLRelationMembership {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::RelationMembershipExpr>,
    pub value: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub r#use: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLRelationMembership {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLRelationMembership {}
impl std::hash::Hash for ProjectSQLRelationMembership {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:392`
pub struct ProjectSQLCapturedField {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CapturedFieldExpr>,
    pub capture: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
}
impl PartialEq for ProjectSQLCapturedField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLCapturedField {}
impl std::hash::Hash for ProjectSQLCapturedField {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:405`
pub struct ProjectSQLCast {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CastExpr>,
    pub value: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLCast {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLCast {}
impl std::hash::Hash for ProjectSQLCast {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:411`
pub struct ProjectSQLScalarCall {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>,
    pub callee_symbol: std::sync::Arc<pietto_ir::ir::model::SymbolId>,
    pub arguments: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLScalarCall {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLScalarCall {}
impl std::hash::Hash for ProjectSQLScalarCall {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:418`
pub struct ProjectSQLListOperation {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>,
    pub reference: std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>,
    pub port: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
    pub operation: String,
    pub body: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub condition: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLListOperation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLListOperation {}
impl std::hash::Hash for ProjectSQLListOperation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:436`
pub struct ProjectSQLElementReference {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>,
    pub operation: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
}
impl PartialEq for ProjectSQLElementReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLElementReference {}
impl std::hash::Hash for ProjectSQLElementReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:446`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLExpression {
    ProjectSQLLiteral(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLLiteral>,
    ),
    ProjectSQLBoundLiteral(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLBoundLiteral>,
    ),
    ProjectSQLParameterRead(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLParameterRead>,
    ),
    ProjectSQLReference(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLReference>,
    ),
    ProjectSQLJoinedReference(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLJoinedReference>,
    ),
    ProjectSQLMatchReference(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLMatchReference>,
    ),
    ProjectSQLUnary(std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLUnary>),
    ProjectSQLBinary(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLBinary>,
    ),
    ProjectSQLComparison(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLComparison>,
    ),
    ProjectSQLIsNull(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLIsNull>,
    ),
    ProjectSQLBetween(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLBetween>,
    ),
    ProjectSQLConditional(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLConditional>,
    ),
    ProjectSQLMembership(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLMembership>,
    ),
    ProjectSQLAny(std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLAny>),
    ProjectSQLAnyReference(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLAnyReference>,
    ),
    ProjectSQLRelationExists(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLRelationExists>,
    ),
    ProjectSQLRelationScalar(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLRelationScalar>,
    ),
    ProjectSQLRelationMembership(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLRelationMembership>,
    ),
    ProjectSQLCapturedField(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLCapturedField>,
    ),
    ProjectSQLCast(std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLCast>),
    ProjectSQLScalarCall(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLScalarCall>,
    ),
    ProjectSQLListOperation(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLListOperation>,
    ),
    ProjectSQLElementReference(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLElementReference>,
    ),
    ProjectSQLResultReference(
        std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLResultReference>,
    ),
    ProjectSQLWindowReference(
        std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowReference>,
    ),
    ProjectSQLAggregateArgumentCall(
        std::sync::Arc<
            crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateArgumentCall,
        >,
    ),
}
impl ProjectSQLExpression {
    /// `expression.ref`.
    pub fn r#ref(&self) -> &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef> {
        match self {
            Self::ProjectSQLLiteral(v) => &v.r#ref,
            Self::ProjectSQLBoundLiteral(v) => &v.r#ref,
            Self::ProjectSQLParameterRead(v) => &v.r#ref,
            Self::ProjectSQLReference(v) => &v.r#ref,
            Self::ProjectSQLJoinedReference(v) => &v.r#ref,
            Self::ProjectSQLMatchReference(v) => &v.r#ref,
            Self::ProjectSQLUnary(v) => &v.r#ref,
            Self::ProjectSQLBinary(v) => &v.r#ref,
            Self::ProjectSQLComparison(v) => &v.r#ref,
            Self::ProjectSQLIsNull(v) => &v.r#ref,
            Self::ProjectSQLBetween(v) => &v.r#ref,
            Self::ProjectSQLConditional(v) => &v.r#ref,
            Self::ProjectSQLMembership(v) => &v.r#ref,
            Self::ProjectSQLAny(v) => &v.r#ref,
            Self::ProjectSQLAnyReference(v) => &v.r#ref,
            Self::ProjectSQLRelationExists(v) => &v.r#ref,
            Self::ProjectSQLRelationScalar(v) => &v.r#ref,
            Self::ProjectSQLRelationMembership(v) => &v.r#ref,
            Self::ProjectSQLCapturedField(v) => &v.r#ref,
            Self::ProjectSQLCast(v) => &v.r#ref,
            Self::ProjectSQLScalarCall(v) => &v.r#ref,
            Self::ProjectSQLListOperation(v) => &v.r#ref,
            Self::ProjectSQLElementReference(v) => &v.r#ref,
            Self::ProjectSQLResultReference(v) => &v.r#ref,
            Self::ProjectSQLWindowReference(v) => &v.r#ref,
            Self::ProjectSQLAggregateArgumentCall(v) => &v.r#ref,
        }
    }
    /// `expression.site` (an aggregate or QUALIFY site as its `ProjectSQLSite` member).
    pub fn site(&self) -> crate::_project::project_sql_plan_expressions::ProjectSQLSite {
        use crate::_project::project_sql_plan_expressions::ProjectSQLSite as S;
        match self {
            Self::ProjectSQLLiteral(v) => v.site.clone(),
            Self::ProjectSQLBoundLiteral(v) => v.site.clone(),
            Self::ProjectSQLParameterRead(v) => v.site.clone(),
            Self::ProjectSQLReference(v) => v.site.clone(),
            Self::ProjectSQLJoinedReference(v) => v.site.clone(),
            Self::ProjectSQLMatchReference(v) => v.site.clone(),
            Self::ProjectSQLUnary(v) => v.site.clone(),
            Self::ProjectSQLBinary(v) => v.site.clone(),
            Self::ProjectSQLComparison(v) => v.site.clone(),
            Self::ProjectSQLIsNull(v) => v.site.clone(),
            Self::ProjectSQLBetween(v) => v.site.clone(),
            Self::ProjectSQLConditional(v) => v.site.clone(),
            Self::ProjectSQLMembership(v) => v.site.clone(),
            Self::ProjectSQLAny(v) => v.site.clone(),
            Self::ProjectSQLAnyReference(v) => v.site.clone(),
            Self::ProjectSQLRelationExists(v) => v.site.clone(),
            Self::ProjectSQLRelationScalar(v) => v.site.clone(),
            Self::ProjectSQLRelationMembership(v) => v.site.clone(),
            Self::ProjectSQLCapturedField(v) => v.site.clone(),
            Self::ProjectSQLCast(v) => v.site.clone(),
            Self::ProjectSQLScalarCall(v) => v.site.clone(),
            Self::ProjectSQLListOperation(v) => v.site.clone(),
            Self::ProjectSQLElementReference(v) => v.site.clone(),
            Self::ProjectSQLResultReference(v) => S::ProjectSQLAggregateSite(v.site.clone()),
            Self::ProjectSQLWindowReference(v) => S::ProjectSQLQualifySite(v.site.clone()),
            Self::ProjectSQLAggregateArgumentCall(v) => S::ProjectSQLAggregateSite(v.site.clone()),
        }
    }
    /// `expression.value_type`.
    pub fn value_type(&self) -> &std::sync::Arc<pietto_semantic::semantic::model::ValueType> {
        match self {
            Self::ProjectSQLLiteral(v) => &v.value_type,
            Self::ProjectSQLBoundLiteral(v) => &v.value_type,
            Self::ProjectSQLParameterRead(v) => &v.value_type,
            Self::ProjectSQLReference(v) => &v.value_type,
            Self::ProjectSQLJoinedReference(v) => &v.value_type,
            Self::ProjectSQLMatchReference(v) => &v.value_type,
            Self::ProjectSQLUnary(v) => &v.value_type,
            Self::ProjectSQLBinary(v) => &v.value_type,
            Self::ProjectSQLComparison(v) => &v.value_type,
            Self::ProjectSQLIsNull(v) => &v.value_type,
            Self::ProjectSQLBetween(v) => &v.value_type,
            Self::ProjectSQLConditional(v) => &v.value_type,
            Self::ProjectSQLMembership(v) => &v.value_type,
            Self::ProjectSQLAny(v) => &v.value_type,
            Self::ProjectSQLAnyReference(v) => &v.value_type,
            Self::ProjectSQLRelationExists(v) => &v.value_type,
            Self::ProjectSQLRelationScalar(v) => &v.value_type,
            Self::ProjectSQLRelationMembership(v) => &v.value_type,
            Self::ProjectSQLCapturedField(v) => &v.value_type,
            Self::ProjectSQLCast(v) => &v.value_type,
            Self::ProjectSQLScalarCall(v) => &v.value_type,
            Self::ProjectSQLListOperation(v) => &v.value_type,
            Self::ProjectSQLElementReference(v) => &v.value_type,
            Self::ProjectSQLResultReference(v) => &v.value_type,
            Self::ProjectSQLWindowReference(v) => &v.value_type,
            Self::ProjectSQLAggregateArgumentCall(v) => &v.value_type,
        }
    }
    /// `expression.expression`: the AST node this plan value stands for.
    pub fn expression(&self) -> pietto_ast::ast_nodes::Expr {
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
    pub fn port(
        &self,
    ) -> Option<&std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>> {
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
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub parent: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub child: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLExpressionOperand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLExpressionOperand {}
impl std::hash::Hash for ProjectSQLExpressionOperand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:486`
pub struct ProjectSQLStagePort {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub kind: crate::_project::project_sql_plan_expressions::ProjectSQLStagePortKind,
    pub key: crate::py::ProjectRowFieldOrLetBindingEtc4210bf,
    pub source: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub type_evidence: crate::py::ProjectRowFieldOrValueType,
}
impl PartialEq for ProjectSQLStagePort {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLStagePort {}
impl std::hash::Hash for ProjectSQLStagePort {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:505`
pub struct ProjectSQLStageContext {
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub ports:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLStagePort>>,
    pub symbols: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>>,
    pub _ports: indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLStagePort>,
    >,
    pub _symbols: indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
    >,
}
impl PartialEq for ProjectSQLStageContext {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLStageContext {}
impl std::hash::Hash for ProjectSQLStageContext {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLStageContext {
    /// py: lines 505-532 (the dataclass `__init__` and its `__post_init__` check).
    #[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
    pub fn new(
        block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        ports: Vec<std::sync::Arc<ProjectSQLStagePort>>,
        symbols: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>>,
    ) -> Result<Self, crate::_project::project_sql_plan::Raised> {
        use std::sync::Arc;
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
        r#ref: &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    ) -> Result<
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLStagePort>,
        crate::_project::project_sql_plan::Raised,
    > {
        use std::sync::Arc;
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
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite,
    pub expression: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub port: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLLetValue {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLLetValue {}
impl std::hash::Hash for ProjectSQLLetValue {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:555`
pub struct ProjectSQLFilter {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2,
    pub predicate: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub retention_effects: Vec<std::sync::Arc<pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect>>,
}
impl PartialEq for ProjectSQLFilter {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLFilter {}
impl std::hash::Hash for ProjectSQLFilter {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:569`
pub struct ProjectSQLExpressionDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    pub expression: pietto_ast::ast_nodes::Expr,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub operand_types: Vec<std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLExpressionDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLExpressionDemand {}
impl std::hash::Hash for ProjectSQLExpressionDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:580`
pub struct ProjectSQLStageValueDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub type_evidence: crate::py::ProjectRowFieldOrValueType,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLStageValueDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLStageValueDemand {}
impl std::hash::Hash for ProjectSQLStageValueDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:589`
pub struct ProjectSQLFilterDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub retention_effects: Vec<std::sync::Arc<pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect>>,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLFilterDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLFilterDemand {}
impl std::hash::Hash for ProjectSQLFilterDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:605`
pub struct ProjectSQLScopeDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub predecessor: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub inputs: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub exports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLScopeDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLScopeDemand {}
impl std::hash::Hash for ProjectSQLScopeDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:615`
pub struct ProjectSQLRowAuthority {
    pub input_schema: std::sync::Arc<pietto_project_core::_project::model::ProjectRowSchema>,
    pub let_scope: std::sync::Arc<pietto_project_core::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub lets: Vec<std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleLetBindingFact>>,
    pub selections: Vec<std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>>,
    pub selected_evidence: Vec<Option<crate::py::ProjectModuleSelectExpressionFactOrProjectNoJoinScalarExpressionEtc5a9c26>>,
    pub selected_references: Vec<Vec<std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>>,
    pub r#where: Option<crate::py::ProjectModuleWhereFactOrProjectNoJoinScalarExpression>,
    pub where_references: Vec<std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>,
}
impl PartialEq for ProjectSQLRowAuthority {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLRowAuthority {}
impl std::hash::Hash for ProjectSQLRowAuthority {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:635`
pub struct ProjectSQLJoinedRowAuthority {
    pub binding_environment: std::sync::Arc<pietto_project_core::_project::project_scalar_bindings::ProjectJoinedScalarBindingEnvironment>,
    pub namespaces: std::sync::Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedLetNamespaces>,
    pub lets: Vec<std::sync::Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetValue>>,
    pub selections: Vec<std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>>,
    pub selected_evidence: Vec<Option<crate::py::ProjectConcreteJoinedNamespaceExpressionOrProjectModuleNestedCarryFactEtc5bca2f>>,
    pub selected_references: Vec<Vec<crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29>>,
    pub r#where: Option<std::sync::Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>>,
    pub where_references: Vec<pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution>,
}
impl PartialEq for ProjectSQLJoinedRowAuthority {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLJoinedRowAuthority {}
impl std::hash::Hash for ProjectSQLJoinedRowAuthority {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:656`
pub fn row_authority(
    ast: &pietto_ast::ast_nodes::Ast,
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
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
    use std::sync::Arc;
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
    ports: &[std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>],
) -> Result<
    Vec<std::sync::Arc<pietto_project_core::_project::model::ProjectRowField>>,
    crate::_project::project_sql_plan::Raised,
> {
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as Rel;
    use pietto_qbir::_project::project_query_block_ir::{
        ProjectIRActiveRowOutput as Active, ProjectIRConcreteQueryBlockEntry as E,
    };
    use std::sync::Arc;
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
    ast: &pietto_ast::ast_nodes::Ast,
    evidence: &crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
) -> Result<
    indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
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
    ast: &pietto_ast::ast_nodes::Ast,
    reference: &crate::_project::project_sql_plan_aggregation::Reference,
) -> Result<pietto_ast::ast_nodes::Expr, crate::_project::project_sql_plan::Raised> {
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
    ast: &pietto_ast::ast_nodes::Ast,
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
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
    nested: &dyn Fn(pietto_ast::ast_nodes::Expr) -> bool,
) -> Option<(
    String,
    pietto_ast::ast_nodes::Expr,
    Option<pietto_ast::ast_nodes::Expr>,
    Option<pietto_ast::ast_nodes::Expr>,
)> {
    use pietto_ast::ast_nodes::{Expr, NameOrDotted};
    let Expr::CallExpr(id) = expression else {
        return None;
    };
    if let Some(generator) =
        pietto_semantic::semantic::aggregates::list_generator_of(ast, expression)
    {
        let generator = ast.get(generator);
        let read = Expr::DottedNameExpr(
            generator
                .source_read
                .expect("list_generator_of keeps a generator with a source read"),
        );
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
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
    nested: &dyn Fn(pietto_ast::ast_nodes::Expr) -> bool,
) -> Result<Vec<pietto_ast::ast_nodes::Expr>, crate::_project::project_sql_plan::Raised> {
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
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
    leaves: &[pietto_ast::ast_nodes::Expr],
    nested: &dyn Fn(pietto_ast::ast_nodes::Expr) -> bool,
) -> Result<Vec<pietto_ast::ast_nodes::Expr>, crate::_project::project_sql_plan::Raised> {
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
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
    leaves: &[pietto_ast::ast_nodes::Expr],
    nested: &dyn Fn(pietto_ast::ast_nodes::Expr) -> bool,
) -> Result<
    indexmap::IndexMap<pietto_ast::ast_nodes::NodeId, (pietto_ast::ast_nodes::Expr, String)>,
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
impl PartialEq for CompiledExpressionPrimitive {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledExpressionPrimitive {}
impl std::hash::Hash for CompiledExpressionPrimitive {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:1019`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CompiledPlanValue {
    CompiledLiteral(std::sync::Arc<crate::_project::project_sql_plan_expressions::CompiledLiteral>),
    CompiledBoundLiteral(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::CompiledBoundLiteral>,
    ),
    CompiledParameterRead(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::CompiledParameterRead>,
    ),
    CompiledPlanValueBase(std::sync::Arc<CompiledPlanValueBase>),
}
impl CompiledPlanValue {
    /// `value.ref`.
    pub fn r#ref(
        &self,
    ) -> &std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    > {
        match self {
            Self::CompiledLiteral(v) => &v.r#ref,
            Self::CompiledBoundLiteral(v) => &v.r#ref,
            Self::CompiledParameterRead(v) => &v.r#ref,
            Self::CompiledPlanValueBase(v) => &v.r#ref,
        }
    }
    /// `value.value_type`.
    pub fn value_type(&self) -> &std::sync::Arc<pietto_semantic::semantic::model::ValueType> {
        match self {
            Self::CompiledLiteral(v) => &v.value_type,
            Self::CompiledBoundLiteral(v) => &v.value_type,
            Self::CompiledParameterRead(v) => &v.value_type,
            Self::CompiledPlanValueBase(v) => &v.value_type,
        }
    }
    /// `value.expression`.
    pub fn expression(&self) -> &std::sync::Arc<CompiledExpressionPrimitive> {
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
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression:
        std::sync::Arc<crate::_project::project_sql_plan_expressions::CompiledExpressionPrimitive>,
    pub operands: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
}
impl PartialEq for CompiledPlanValueBase {
    /// Python identity (`eq=False`).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledPlanValueBase {}
impl std::hash::Hash for CompiledPlanValueBase {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:1027`
#[derive(Debug)]
pub struct CompiledLiteral {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression:
        std::sync::Arc<crate::_project::project_sql_plan_expressions::CompiledExpressionPrimitive>,
    pub operands: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
}
impl PartialEq for CompiledLiteral {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledLiteral {}
impl std::hash::Hash for CompiledLiteral {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:1032`
#[derive(Debug)]
pub struct CompiledBoundLiteral {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression:
        std::sync::Arc<crate::_project::project_sql_plan_expressions::CompiledExpressionPrimitive>,
    pub operands: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub r#use: std::sync::Arc<crate::_project::project_sql_plan::CompiledBindUse>,
}
impl PartialEq for CompiledBoundLiteral {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledBoundLiteral {}
impl std::hash::Hash for CompiledBoundLiteral {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:1037`
#[derive(Debug)]
pub struct CompiledQueryParameter {
    pub ordinal: i64,
    pub label: String,
    pub tag: String,
    pub nullable: bool,
    pub decimal: Option<(i64, i64)>,
}
impl PartialEq for CompiledQueryParameter {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledQueryParameter {}
impl std::hash::Hash for CompiledQueryParameter {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_expressions.py:1048`
#[derive(Debug)]
pub struct CompiledParameterRead {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression:
        std::sync::Arc<crate::_project::project_sql_plan_expressions::CompiledExpressionPrimitive>,
    pub operands: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub parameter: std::sync::Arc<CompiledQueryParameter>,
}
impl PartialEq for CompiledParameterRead {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledParameterRead {}
impl std::hash::Hash for CompiledParameterRead {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
